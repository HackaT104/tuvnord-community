import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { call, newKey, type ChannelView, type ChatEvent, type ChatMessage, type ChatMessagePage, type ChatTopic, type ChatTopicPage } from "@/lib/api";
import { ChatSocket, type SocketStatus } from "@/lib/chatSocket";
import { chatReducer, initialChat, type ChatState, type Pending } from "@/lib/chatState";

const READ_EVERY_MS = 2_000; // đánh dấu đã đọc dùng chung hạn mức 120 lần ghi/phút ⇒ gộp lại

function loadOutbox(key: string): Pending[] {
  try {
    const v = JSON.parse(sessionStorage.getItem(key) ?? "[]") as Pending[];
    return v.map((o) => ({ ...o, error: o.error ?? "Chưa gửi được ở lần mở trước" }));
  } catch { return []; }
}

/** Dữ liệu một cộng đồng: REST để tải, WebSocket để cập nhật. Quy tắc: đăng ký trước, tải REST sau. */
export function useChat(communityId: string, me: string, channelId: string | undefined, topicId: string | undefined) {
  const boxKey = `chat-outbox:${me}:${communityId}`;
  const [state, dispatch] = useReducer(chatReducer, initialChat, (s): ChatState => ({ ...s, outbox: loadOutbox(boxKey) }));
  const [status, setStatus] = useState<SocketStatus>("connecting");
  /** Tăng mỗi khi phải tải lại từ REST; 0 = chưa biết kết nối thành hay bại. */
  const [sync, setSync] = useState(0);
  const [channelsError, setChannelsError] = useState<"error" | "gone" | null>(null);
  const [arrived, setArrived] = useState<ChatMessage[]>([]);
  const socket = useRef<ChatSocket | null>(null);
  const latest = useRef(state);
  const seen = useRef(false); // người dùng đang nhìn vào cuối hội thoại
  const unknown = useRef(new Map<string, number>());
  const inflight = useRef(new Set<string>());
  useEffect(() => { latest.current = state; });

  const loadChannels = useCallback(async () => {
    const r = await call<ChannelView[]>("GET", `/api/communities/${communityId}/channels`);
    if (r.ok) { dispatch({ t: "channels", items: r.data }); setChannelsError(null); socket.current?.setChannels(r.data.map((c) => c.id)); }
    else setChannelsError(r.status === 404 ? "gone" : "error");
    return r.ok;
  }, [communityId]);

  // eslint-disable-next-line react-hooks/set-state-in-effect -- setState chỉ chạy sau khi fetch xong
  useEffect(() => { void loadChannels(); }, [loadChannels]);

  const onEvent = useCallback((ev: ChatEvent) => {
    const s = latest.current;
    const active = s.conv?.topicId === ev.topic.id;
    const m = ev.message;
    dispatch({ t: "event", ev, me, seen: active && seen.current });
    if (active && m && ev.event === "chat.message.created" && m.author_id !== me && m.status === "visible") setArrived((a) => [...a.slice(-20), m]);
    if (s.topics[ev.topic.id]) return;
    // Topic chưa biết (kênh khác hoặc vừa tạo): hỏi một lần để biết có tắt tiếng không rồi mới cộng số chưa đọc.
    const by = Number(ev.event === "chat.message.created" && m !== null && m.author_id !== me && m.status === "visible");
    const pending = unknown.current;
    const already = pending.get(ev.topic.id);
    pending.set(ev.topic.id, (already ?? 0) + by);
    if (already !== undefined) return;
    void call<ChatTopic>("GET", `/api/chat-topics/${ev.topic.id}`).then((r) => {
      const add = pending.get(ev.topic.id) ?? 0;
      pending.delete(ev.topic.id);
      if (r.ok) dispatch({ t: "topic", topic: r.data, addUnread: add });
    });
  }, [me]);

  const ready = state.channels !== null;
  useEffect(() => {
    if (!ready) return;
    let first = true;
    const s = new ChatSocket((latest.current.channels ?? []).map((c) => c.id), {
      onEvent,
      onStatus: (st) => {
        setStatus(st);
        // Không nối được WebSocket thì vẫn phải xem được nội dung.
        if (st !== "online") setSync((n) => n || 1);
      },
      onResync: () => {
        setSync((n) => n + 1);
        if (!first) void loadChannels();
        first = false;
      },
      onRevoked: (ids) => dispatch({ t: "revoked", ids }),
    });
    socket.current = s;
    s.start();
    return () => { s.stop(); socket.current = null; };
  }, [ready, onEvent, loadChannels]);

  // --- danh sách topic ---
  const loadTopics = useCallback(async (ch: string, before?: number) => {
    const r = await call<ChatTopicPage>("GET", `/api/channels/${ch}/chat-topics${before ? `?before=${before}` : ""}`);
    dispatch(r.ok ? { t: "topics", channelId: ch, page: r.data, append: before !== undefined } : { t: "topicsFailed", channelId: ch });
  }, []);
  useEffect(() => { if (sync > 0 && channelId) void loadTopics(channelId); }, [sync, channelId, loadTopics]);

  // --- hội thoại ---
  const loadConv = useCallback(async (id: string) => {
    dispatch({ t: "open", topicId: id });
    const [t, p] = await Promise.all([
      call<ChatTopic>("GET", `/api/chat-topics/${id}`),
      call<ChatMessagePage>("GET", `/api/chat-topics/${id}/messages?limit=100`),
    ]);
    if (t.ok && p.ok) dispatch({ t: "latest", topicId: id, page: p.data, topic: t.data });
    else dispatch({ t: "convFailed", topicId: id, gone: (!t.ok && t.status === 404) || (!p.ok && p.status === 404) });
  }, []);
  useEffect(() => { if (sync > 0 && topicId) void loadConv(topicId); }, [sync, topicId, loadConv]);

  const loadOlder = useCallback(async () => {
    const c = latest.current.conv;
    if (!c || c.items.length === 0) return false;
    const r = await call<ChatMessagePage>("GET", `/api/chat-topics/${c.topicId}/messages?before=${c.items[0].id}`);
    if (r.ok) dispatch({ t: "older", topicId: c.topicId, page: r.data });
    return r.ok;
  }, []);

  // --- đã đọc: cập nhật màn hình ngay, gửi máy chủ gộp theo nhịp ---
  const read = useRef<{ topicId: string; upTo: number; timer: ReturnType<typeof setTimeout> } | null>(null);
  const flushRead = useCallback(() => {
    const r = read.current;
    if (!r) return;
    clearTimeout(r.timer);
    read.current = null;
    const capped = latest.current.channels?.some((c) => c.unread >= 99);
    void call("PUT", `/api/chat-topics/${r.topicId}/read`, { last_read_message_id: r.upTo }).then((x) => {
      if (x.ok) window.dispatchEvent(new Event("chat:read")); // số trên phong thư (Shell)
      if (x.ok && capped) void loadChannels(); // số đã chạm trần nên phép trừ ở client không còn đúng
    });
  }, [loadChannels]);
  // Nhận topic từ lần vẽ hiện tại: `latest` chỉ cập nhật sau layout effect nên lúc vừa mở vẫn là bản cũ.
  const markRead = useCallback((t: ChatTopic, upTo: number) => {
    const id = t.id;
    if (upTo <= t.last_read_message_id) return;
    dispatch({ t: "read", topicId: id, upTo });
    if (read.current && read.current.topicId !== id) flushRead();
    if (read.current) read.current.upTo = upTo;
    else read.current = { topicId: id, upTo, timer: setTimeout(flushRead, READ_EVERY_MS) };
  }, [flushRead]);
  useEffect(() => flushRead, [topicId, flushRead]);
  const setSeen = useCallback((v: boolean) => { seen.current = v; }, []);

  // --- gửi ---
  useEffect(() => {
    try {
      if (state.outbox.length) sessionStorage.setItem(boxKey, JSON.stringify(state.outbox)); else sessionStorage.removeItem(boxKey);
    } catch { /* bỏ qua */ }
    if (status !== "online") return;
    for (const o of state.outbox) {
      if (o.error !== null || inflight.current.has(o.key)) continue;
      inflight.current.add(o.key);
      void socket.current?.send(o.topicId, o.body, o.key).then((r) => {
        inflight.current.delete(o.key);
        if (r.kind === "ack") dispatch({ t: "sent", key: o.key, message: r.message });
        else if (r.kind === "error") dispatch({ t: "sendFailed", key: o.key, error: r.message });
        // dropped: giữ nguyên trong hàng; effect chạy lại khi có kết nối, cùng khóa ⇒ không nhân đôi.
      });
    }
  }, [state.outbox, status, boxKey]);
  const send = useCallback((id: string, body: string) => dispatch({ t: "queue", item: { key: newKey(), topicId: id, body, at: new Date().toISOString(), error: null } }), []);
  const retryNow = useCallback(() => socket.current?.retryNow(), []);

  return { state, dispatch, status, channelsError, loadChannels, loadTopics, loadConv, loadOlder, markRead, setSeen, send, retryNow, arrived };
}
export type Chat = ReturnType<typeof useChat>;
