import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ChatSocket, type SocketStatus } from "./chatSocket";

class FakeWS {
  static all: FakeWS[] = [];
  onopen: (() => void) | null = null;
  onclose: ((e: { code: number }) => void) | null = null;
  onmessage: ((e: { data: string }) => void) | null = null;
  sent: Record<string, unknown>[] = [];
  constructor(public url: string) { FakeWS.all.push(this); }
  send(s: string) { this.sent.push(JSON.parse(s) as Record<string, unknown>); }
  close() {}
  say(v: unknown) { this.onmessage?.({ data: JSON.stringify(v) }); }
}
const ws = () => FakeWS.all[FakeWS.all.length - 1];
let ticketStatus = 201;
const log = { status: [] as SocketStatus[], resync: 0 };
let s: ChatSocket;
const tick = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
const ready = (resume: string, id: string) => { ws().onopen?.(); ws().say({ type: "ready", event_id: id, resume, channel_ids: ["k"], denied_channel_ids: [] }); };

beforeEach(async () => {
  vi.useFakeTimers();
  vi.spyOn(Math, "random").mockReturnValue(1);
  FakeWS.all = [];
  ticketStatus = 201;
  Object.assign(log, { status: [], resync: 0 });
  vi.stubGlobal("WebSocket", FakeWS);
  vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ ticket: `v${FakeWS.all.length}`, expires_in_secs: 30 }), { status: ticketStatus })));
  s = new ChatSocket(["k"], { onStatus: (x) => log.status.push(x), onEvent: () => {}, onResync: () => { log.resync++; }, onRevoked: () => {} });
  s.start();
  await tick();
});
afterEach(() => { s.stop(); vi.useRealTimers(); vi.unstubAllGlobals(); vi.restoreAllMocks(); });

describe("kết nối realtime", () => {
  it("vé nằm trong khung hello, không nằm trong URL; nối lại dùng vé mới và last_event_id", async () => {
    ready("fresh", "e.5");
    expect(ws().url).not.toContain("v0");
    expect(ws().sent[0]).toEqual({ type: "hello", ticket: "v0", last_event_id: null, channel_ids: ["k"] });
    ws().say({ type: "event", id: "e.6", event: "chat.topic.changed", topic: {}, message: null });
    ws().onclose?.({ code: 1006 });
    await tick(1_000);
    ready("replayed", "e.6");
    expect(ws().sent[0]).toMatchObject({ ticket: "v1", last_event_id: "e.6" });
    expect(log).toEqual({ status: ["online", "offline", "online"], resync: 1 }); // phát lại đủ ⇒ không tải lại
  });
  it("resync_required ⇒ tải lại đúng một lần mỗi lần", async () => {
    ready("fresh", "e.1");
    ws().say({ type: "resync_required", event_id: "e.2" });
    expect(log.resync).toBe(2);
    ws().onclose?.({ code: 1006 });
    await tick(1_000);
    ws().say({ type: "resync_required", event_id: "f.0" });
    ready("resync_required", "f.0");
    expect(log.resync).toBe(3);
  });
  it("rớt giữa chừng khi đang gửi ⇒ báo dropped để gửi lại bằng khóa cũ", async () => {
    ready("fresh", "e.1");
    const a = s.send("t", "x", "khoa-12345"), b = s.send("t", "y", "khoa-67890");
    ws().say({ type: "error", ref: "khoa-67890", code: "rate_limited", message: "chậm lại" });
    expect((await b).kind).toBe("error");
    ws().onclose?.({ code: 1006 });
    expect((await a).kind).toBe("dropped");
    expect((await s.send("t", "z", "khoa-00000")).kind).toBe("dropped");
  });
  it("4409 không tự nối lại (nếu không hai tab giành nhau mãi)", async () => {
    ready("fresh", "e.1");
    ws().onclose?.({ code: 4409 });
    await tick(120_000);
    expect(FakeWS.all).toHaveLength(1);
    expect(log.status.at(-1)).toBe("replaced");
    s.retryNow();
    await tick();
    expect(FakeWS.all).toHaveLength(2);
  });
  it("hết phiên (vé trả 401) ⇒ dừng, không gọi dồn dập", async () => {
    ready("fresh", "e.1");
    ticketStatus = 401;
    ws().onclose?.({ code: 4401 });
    await tick(300_000);
    expect(log.status.at(-1)).toBe("signed_out");
    expect(vi.mocked(fetch)).toHaveBeenCalledTimes(2);
  });
  it("bị cắt liên tục ngay sau khi nối ⇒ khoảng chờ vẫn tăng", async () => {
    for (const wait of [1_000, 2_000, 4_000]) {
      ready("fresh", "e.1");
      const n = FakeWS.all.length;
      ws().onclose?.({ code: 4413 });
      await tick(wait - 1);
      expect(FakeWS.all).toHaveLength(n);
      await tick(1);
      expect(FakeWS.all).toHaveLength(n + 1);
    }
  });
  it("máy chủ im lặng: ping không được trả lời ⇒ coi là đứt", async () => {
    ready("fresh", "e.1");
    await tick(25_000);
    expect(ws().sent.at(-1)).toEqual({ type: "ping" });
    ws().say({ type: "pong", event_id: "e.9" });
    await tick(25_000);
    expect(log.status.at(-1)).toBe("online");
    await tick(25_000);
    expect(log.status.at(-1)).toBe("offline");
  });
});
