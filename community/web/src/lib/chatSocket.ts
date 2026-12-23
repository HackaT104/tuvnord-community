import { call, type ChatEvent, type ChatMessage, type WsTicket } from "./api";

/** Client của docs/REALTIME_PROTOCOL.md. Không giữ trạng thái chat: chỉ kết nối, nối lại, và chuyển sự kiện. */
export type SocketStatus = "connecting" | "online" | "offline" | "replaced" | "signed_out";
export type SendResult = { kind: "ack"; message: ChatMessage } | { kind: "error"; code: string; message: string } | { kind: "dropped" };
export interface SocketHandlers {
  onStatus: (s: SocketStatus) => void;
  onEvent: (e: ChatEvent) => void;
  /** Có thể đã sót sự kiện: phải tải lại qua REST. Gọi cả ở lần sẵn sàng đầu tiên. */
  onResync: () => void;
  onRevoked: (channelIds: string[]) => void;
}

const PING_MS = 25_000;
const READY_TIMEOUT_MS = 10_000;
const MAX_BACKOFF_MS = 30_000;

type Frame =
  | ChatEvent
  | { type: "ready"; event_id: string; resume: string }
  | { type: "resync_required" | "pong"; event_id: string }
  | { type: "unsubscribed"; channel_ids: string[]; reason: string }
  | { type: "ack"; ref: string; message: ChatMessage }
  | { type: "error"; ref: string | null; code: string; message: string };

export class ChatSocket {
  private ws: WebSocket | null = null;
  private lastId: string | null = null;
  private status: SocketStatus = "connecting";
  private attempt = 0;
  private onlineSince = 0;
  private stopped = false;
  private quiet = false; // đã ping mà chưa nhận được gì
  private gen = 0;
  private timers: { retry?: ReturnType<typeof setTimeout>; ready?: ReturnType<typeof setTimeout>; ping?: ReturnType<typeof setInterval>; probe?: ReturnType<typeof setTimeout> } = {};
  private waiting = new Map<string, (r: SendResult) => void>();
  private channels: string[];
  private readonly h: SocketHandlers;

  constructor(channels: string[], h: SocketHandlers) {
    this.channels = channels;
    this.h = h;
  }

  start() {
    window.addEventListener("online", this.wake);
    window.addEventListener("offline", this.lost);
    document.addEventListener("visibilitychange", this.visible);
    void this.connect();
  }

  stop() {
    this.stopped = true;
    window.removeEventListener("online", this.wake);
    window.removeEventListener("offline", this.lost);
    document.removeEventListener("visibilitychange", this.visible);
    this.teardown();
  }

  /** Nối lại ngay theo yêu cầu người dùng (vd. sau khi bị tab khác thay chỗ). */
  retryNow() {
    this.attempt = 0;
    this.teardown();
    this.set("offline");
    void this.connect();
  }

  setChannels(ids: string[]) {
    const added = ids.filter((i) => !this.channels.includes(i));
    this.channels = ids;
    if (added.length && this.status === "online") this.ws?.send(JSON.stringify({ type: "subscribe", channel_ids: added }));
  }

  /** `dropped` ⇒ không biết máy chủ đã nhận chưa: gửi lại sau khi nối lại, dùng ĐÚNG `key` cũ. */
  send(topicId: string, body: string, key: string): Promise<SendResult> {
    if (this.status !== "online" || !this.ws) return Promise.resolve({ kind: "dropped" });
    this.ws.send(JSON.stringify({ type: "send", topic_id: topicId, body_md: body, idempotency_key: key }));
    return new Promise((res) => this.waiting.set(key, res));
  }

  private set(s: SocketStatus) {
    if (s === this.status) return;
    this.status = s;
    this.h.onStatus(s);
  }

  private wake = () => { if (this.status === "offline") { clearTimeout(this.timers.retry); this.attempt = 0; void this.connect(); } };
  private lost = () => { if (this.status === "online" || this.status === "connecting") this.closed(0); };
  // Máy vừa thức dậy: kết nối có thể đã chết mà trình duyệt chưa biết ⇒ hỏi ngay, không chờ tới nhịp ping.
  private visible = () => {
    if (document.visibilityState !== "visible") return;
    if (this.status === "offline") return this.wake();
    if (this.status !== "online") return;
    this.ping();
    clearTimeout(this.timers.probe);
    this.timers.probe = setTimeout(() => { if (this.quiet) this.closed(0); }, 5_000);
  };

  private ping() {
    this.quiet = true;
    this.ws?.send('{"type":"ping"}');
  }

  private teardown() {
    this.gen++;
    clearTimeout(this.timers.retry);
    clearTimeout(this.timers.ready);
    clearTimeout(this.timers.probe);
    clearInterval(this.timers.ping);
    const ws = this.ws;
    this.ws = null;
    if (ws) { ws.onmessage = ws.onclose = ws.onopen = null; ws.close(); }
    const waiting = [...this.waiting.values()];
    this.waiting.clear();
    for (const w of waiting) w({ kind: "dropped" });
  }

  private closed(code: number) {
    const lasted = this.onlineSince ? Date.now() - this.onlineSince : 0;
    this.onlineSince = 0;
    this.teardown();
    if (this.stopped) return;
    if (code === 4409) return this.set("replaced");
    this.set("offline");
    // Chỉ coi là "đã ổn" nếu trụ được 10 s; nếu không, bị cắt liên tục sẽ thành vòng nối lại dồn dập.
    if (lasted > 10_000) this.attempt = 0;
    const base = code === 1012 ? 4_000 : Math.min(MAX_BACKOFF_MS, 1_000 * 2 ** this.attempt);
    this.attempt++;
    this.timers.retry = setTimeout(() => void this.connect(), base * (0.5 + Math.random() / 2));
  }

  private async connect() {
    this.teardown();
    const gen = this.gen;
    const t = await call<WsTicket>("POST", "/api/ws/ticket");
    if (gen !== this.gen || this.stopped) return;
    if (!t.ok) return t.status === 401 ? this.set("signed_out") : this.closed(0);
    const ws = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/ws`);
    this.ws = ws;
    this.timers.ready = setTimeout(() => this.closed(0), READY_TIMEOUT_MS);
    ws.onopen = () => ws.send(JSON.stringify({ type: "hello", ticket: t.data.ticket, last_event_id: this.lastId, channel_ids: this.channels }));
    ws.onclose = (e) => this.closed(e.code);
    ws.onmessage = (e) => { this.quiet = false; this.receive(JSON.parse(String(e.data)) as Frame); };
  }

  private receive(f: Frame) {
    switch (f.type) {
      case "event":
        this.lastId = f.id;
        return this.h.onEvent(f);
      case "ready":
        clearTimeout(this.timers.ready);
        this.lastId = f.event_id;
        this.onlineSince = Date.now();
        this.timers.ping = setInterval(() => (this.quiet ? this.closed(0) : this.ping()), PING_MS);
        if (f.resume !== "replayed") this.h.onResync();
        return this.set("online");
      case "resync_required":
        this.lastId = f.event_id;
        // Trong lúc bắt tay, `ready` theo ngay sau sẽ báo tải lại.
        if (this.status === "online") this.h.onResync();
        return;
      case "pong":
        this.lastId = f.event_id;
        return;
      case "unsubscribed":
        if (f.reason === "access_lost") this.h.onRevoked(f.channel_ids);
        return;
      case "ack":
        this.waiting.get(f.ref)?.({ kind: "ack", message: f.message });
        this.waiting.delete(f.ref);
        return;
      case "error":
        if (!f.ref) return;
        this.waiting.get(f.ref)?.({ kind: "error", code: f.code, message: f.message });
        this.waiting.delete(f.ref);
    }
  }
}
