import { describe, expect, it } from "vitest";
import type { ChannelView, ChatEvent, ChatMessage, ChatTopic } from "./api";
import { chatReducer as run, initialChat, mergeMessages, rows, topicsOf, type ChatAction, type ChatState } from "./chatState";
import { parseTime } from "./time";

const msg = (id: number, x: Partial<ChatMessage> = {}): ChatMessage => ({ id, uid: `u${id}`, topic_id: "t1", author_id: "lan", author_name: "Lan", body_html: `<p>${id}</p>`, status: "visible", edited: false, reactions: [], created_at: "2026-01-02 03:04:05.678901+00", ...x });
const topic = (id: string, last: number, x: Partial<ChatTopic> = {}): ChatTopic => ({ id, channel_id: "k", community_id: "c", title: id, resolved: false, created_by: "lan", last_message_id: last, last_message_at: "", last_author: null, last_excerpt: null, muted: false, last_read_message_id: last, unread: 0, ...x });
const ch = (x: Partial<ChannelView> = {}): ChannelView => ({ id: "k", community_id: "c", slug: "k", name: "k", is_private: false, archived: false, muted: false, unread: 0, ...x });
const ev = (m: ChatMessage | null, x: Partial<ChatEvent> = {}): ChatEvent => ({ type: "event", id: "e.1", event: "chat.message.created", community_id: "c", channel_id: "k", topic: { id: m?.topic_id ?? "t1", title: "t1", resolved: false, last_message_id: m?.id ?? 0 }, message: m, ...x });
const go = (s: ChatState, ...a: ChatAction[]) => a.reduce(run, s);
const base = go(initialChat, { t: "channels", items: [ch()] }, { t: "topics", channelId: "k", append: false, page: { items: [topic("t1", 10), topic("t2", 9)], next_before: null } });
const opened = go(base, { t: "open", topicId: "t1" }, { t: "latest", topicId: "t1", topic: topic("t1", 10), page: { items: [msg(8), msg(9), msg(10)], has_more: true } });

describe("trạng thái chat", () => {
  it("reaction: đổi ngay, gọi lại không đếm đôi, hoàn tác về như cũ; ack đến muộn không xóa reaction", () => {
    const r = (s: ChatState) => s.conv?.items.find((m) => m.uid === "u9")?.reactions.map((x) => [x.emoji, x.count, x.mine]);
    const on = (emoji: string, v: boolean): ChatAction => ({ t: "react", uid: "u9", emoji, on: v });
    const others = go(opened, { t: "event", me: "me", seen: true, ev: ev(msg(9, { reactions: [{ emoji: "like", count: 2, mine: false, names: ["Lan", "Mai"] }] }), { event: "chat.message.changed" }) });
    expect(r(go(others, on("like", true), on("like", true), on("eyes", true)))).toEqual([["like", 3, true], ["eyes", 1, true]]);
    expect(r(go(others, on("like", true), on("eyes", true), on("eyes", false), on("like", false), on("like", false)))).toEqual([["like", 2, false]]);
    expect(r(go(others, { t: "sent", key: "k", message: msg(9) }))).toEqual([["like", 2, false]]);
  });
  it("sự kiện đến TRONG LÚC tải REST đè lên bản tải cũ hơn", () => {
    const s = go(base, { t: "open", topicId: "t1" }, { t: "event", me: "me", seen: false, ev: ev(msg(9, { status: "removed", body_html: "" }), { event: "chat.message.changed" }) }, { t: "event", me: "me", seen: false, ev: ev(msg(11)) },
      { t: "latest", topicId: "t1", topic: topic("t1", 10), page: { items: [msg(8), msg(9), msg(10)], has_more: false } });
    expect(s.conv?.items.map((m) => [m.id, m.status])).toEqual([[8, "visible"], [9, "removed"], [10, "visible"], [11, "visible"]]);
    expect(s.topics.t1.last_message_id).toBe(11); // bản REST cũ không kéo topic lùi lại
  });
  it("tin được duyệt nhận id mới: không nhân đôi, chuyển đúng chỗ", () => {
    expect(mergeMessages([msg(1), msg(2, { uid: "p", status: "pending" }), msg(3)], [msg(4, { uid: "p" })]).map((m) => m.id)).toEqual([1, 3, 4]);
  });
  it("sửa một tin cũ hơn phần đã tải không tạo lỗ hổng trong lịch sử", () => {
    expect(go(opened, { t: "event", me: "me", seen: false, ev: ev(msg(3), { event: "chat.message.changed" }) }).conv?.items[0].id).toBe(8);
  });
  it("chưa đọc: chỉ cộng tin MỚI của người khác, không cộng khi đang xem; sự kiện lặp không cộng hai lần", () => {
    const e = (m: ChatMessage, seen = false): ChatAction => ({ t: "event", me: "me", seen, ev: ev(m) });
    const s = go(base, e(msg(11)), e(msg(11)), e(msg(12, { author_id: "me" })), e(msg(13), true), e(msg(14, { status: "pending" })));
    expect([s.topics.t1.unread, s.channels?.[0].unread]).toEqual([1, 1]);
    const r = run(s, { t: "read", topicId: "t1", upTo: 14 });
    expect([r.topics.t1.unread, r.channels?.[0].unread]).toEqual([0, 0]);
  });
  it("topic tắt tiếng: đếm riêng, không cộng vào kênh", () => {
    const s = go(base, { t: "topic", topic: topic("t2", 9, { muted: true }) }, { t: "event", me: "me", seen: false, ev: ev(msg(11, { topic_id: "t2" })) });
    expect([s.topics.t2.unread, s.channels?.[0].unread]).toEqual([1, 0]);
  });
  it("mất quyền kênh: xóa nội dung khỏi bộ nhớ ngay", () => {
    const s = run(opened, { t: "revoked", ids: ["k"] });
    expect([s.conv?.status, s.conv?.items, s.channels, Object.keys(s.topics)]).toEqual(["gone", [], [], []]);
  });
  it("sắp xếp topic: chưa đọc lên trên, trừ topic tắt tiếng", () => {
    const s = go(base, { t: "topics", channelId: "k", append: true, page: { items: [topic("cũ", 2, { unread: 3 }), topic("im", 1, { unread: 9, muted: true })], next_before: null } });
    expect(topicsOf(s, "k").map((t) => t.id)).toEqual(["cũ", "t1", "t2", "im"]);
  });
  it("vạch chưa đọc nằm trước tin đầu tiên của NGƯỜI KHÁC; gộp tin liên tiếp cùng người", () => {
    const r = rows([msg(1), msg(2), msg(3, { author_id: "me" }), msg(4), msg(5)], 2, "me");
    expect(r.map((x) => x.unreadStart)).toEqual([false, false, false, true, false]);
    expect(r.map((x) => x.compact)).toEqual([false, true, false, false, true]);
  });
  it("dòng xem trước: cập nhật theo tin mới, biến mất khi tin cuối bị gỡ", () => {
    const e = (m: ChatMessage, event: ChatEvent["event"]): ChatAction => ({ t: "event", me: "me", seen: false, ev: ev(m, { event }) });
    const s = go(base, e(msg(11, { body_html: "<p>a &lt;b&gt;</p>" }), "chat.message.created"));
    expect([s.topics.t1.last_author, s.topics.t1.last_excerpt]).toEqual(["Lan", "a <b>"]);
    const old = go(s, e(msg(8, { body_html: "<p>cũ</p>" }), "chat.message.changed"));
    expect(old.topics.t1.last_excerpt).toBe("a <b>");
    const gone = go(s, e(msg(11, { status: "removed", body_html: "<p>chỉ staff thấy</p>" }), "chat.message.changed"));
    expect([gone.topics.t1.last_author, gone.topics.t1.last_excerpt]).toEqual([null, null]);
  });
  it("đọc được thời gian dạng text của PostgreSQL ở mọi trình duyệt", () => {
    expect(parseTime("2026-01-02 03:04:05.678901+00").toISOString()).toBe("2026-01-02T03:04:05.678Z");
    expect(parseTime("2026-01-02 03:04:05+07").toISOString()).toBe("2026-01-01T20:04:05.000Z");
  });
});
