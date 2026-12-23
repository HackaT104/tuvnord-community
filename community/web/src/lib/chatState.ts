import type { ChannelView, ChatEvent, ChatMessage, ChatMessagePage, ChatTopic, ChatTopicPage } from "./api";
import { parseTime } from "./time";

/** Trạng thái chat thuần (không I/O) để kiểm thử được các tình huống đua giữa REST và sự kiện. */
export interface Pending { key: string; topicId: string; body: string; at: string; error: string | null }
export interface Conversation {
  topicId: string;
  status: "loading" | "ok" | "error" | "gone";
  items: ChatMessage[];
  /** Tin đến qua sự kiện kể từ lúc bắt đầu tải: áp ĐÈ lên bản tải vì mới hơn. */
  live: ChatMessage[];
  hasOlder: boolean;
  /** Vạch "tin chưa đọc" nằm sau id này; giữ nguyên trong suốt lần mở. */
  divider: number | null;
}
export interface ChatState {
  channels: ChannelView[] | null;
  topics: Record<string, ChatTopic>;
  /** Trang topic đã tải theo kênh; undefined = chưa tải. */
  lists: Record<string, { next: number | null } | "error" | undefined>;
  conv: Conversation | null;
  outbox: Pending[];
}
export const initialChat: ChatState = { channels: null, topics: {}, lists: {}, conv: null, outbox: [] };
export const CAP = 100;

export type ChatAction =
  | { t: "channels"; items: ChannelView[] }
  | { t: "revoked"; ids: string[] }
  | { t: "topics"; channelId: string; page: ChatTopicPage; append: boolean }
  | { t: "topicsFailed"; channelId: string }
  | { t: "topic"; topic: ChatTopic; addUnread?: number }
  | { t: "muteChannel"; id: string; muted: boolean }
  | { t: "open"; topicId: string }
  | { t: "latest"; topicId: string; page: ChatMessagePage; topic: ChatTopic }
  | { t: "older"; topicId: string; page: ChatMessagePage }
  | { t: "convFailed"; topicId: string; gone: boolean }
  | { t: "message"; message: ChatMessage }
  | { t: "react"; uid: string; emoji: string; on: boolean }
  | { t: "event"; ev: ChatEvent; me: string; seen: boolean }
  | { t: "read"; topicId: string; upTo: number }
  | { t: "queue"; item: Pending }
  | { t: "sent"; key: string; message: ChatMessage }
  | { t: "sendFailed"; key: string; error: string | null }
  | { t: "discard"; key: string };

export function mergeMessages(...lists: ChatMessage[][]): ChatMessage[] {
  const m = new Map<string, ChatMessage>();
  for (const l of lists) for (const x of l) m.set(x.uid, x);
  return [...m.values()].sort((a, b) => a.id - b.id);
}

const bump = (n: number, by: number) => Math.max(0, Math.min(CAP, n + by));
const patchChannel = (s: ChatState, id: string, f: (c: ChannelView) => ChannelView) => s.channels?.map((c) => (c.id === id ? f(c) : c)) ?? null;

function applyMessage(c: Conversation | null, m: ChatMessage): Conversation | null {
  if (!c || c.topicId !== m.topic_id) return c;
  // Tin cũ hơn phần đã tải: bỏ qua, nếu không sẽ tạo lỗ hổng giữa lịch sử.
  const known = c.items.some((x) => x.uid === m.uid);
  if (c.status === "ok" && !known && c.hasOlder && c.items.length > 0 && m.id < c.items[0].id) return c;
  return { ...c, items: mergeMessages(c.items, [m]), live: mergeMessages(c.live, [m]) };
}

/** Bật/tắt reaction của mình; đã đúng trạng thái thì không đổi (gọi lại để hoàn tác an toàn). */
function setMine(rs: ChatMessage["reactions"], emoji: string, on: boolean): ChatMessage["reactions"] {
  const r = rs.find((x) => x.emoji === emoji);
  if ((r?.mine ?? false) === on) return rs;
  if (!r) return [...rs, { emoji, count: 1, mine: true, names: ["Bạn"] }];
  return rs.map((x) => (x === r ? { ...x, mine: on, count: x.count + (on ? 1 : -1) } : x)).filter((x) => x.count > 0);
}

export function chatReducer(s: ChatState, a: ChatAction): ChatState {
  switch (a.t) {
    case "channels":
      return { ...s, channels: a.items };
    case "revoked": {
      const gone = new Set(a.ids);
      const conv = s.conv && gone.has(s.topics[s.conv.topicId]?.channel_id ?? "") ? { ...s.conv, status: "gone" as const, items: [], live: [] } : s.conv;
      return { ...s, conv, channels: s.channels?.filter((c) => !gone.has(c.id)) ?? null, topics: Object.fromEntries(Object.entries(s.topics).filter(([, t]) => !gone.has(t.channel_id))) };
    }
    case "topics": {
      const top = a.page.items[0]?.last_message_id ?? 0;
      const topics = { ...s.topics };
      // Tải lại từ đầu: bỏ bản cũ của kênh, trừ topic vừa có hoạt động mới hơn cả trang vừa tải.
      if (!a.append) for (const t of Object.values(s.topics)) if (t.channel_id === a.channelId && t.last_message_id <= top && t.id !== s.conv?.topicId) delete topics[t.id];
      for (const t of a.page.items) if (!((topics[t.id]?.last_message_id ?? 0) > t.last_message_id)) topics[t.id] = t;
      return { ...s, topics, lists: { ...s.lists, [a.channelId]: { next: a.page.next_before ?? null } } };
    }
    case "topicsFailed":
      return { ...s, lists: { ...s.lists, [a.channelId]: "error" } };
    case "topic":
      return {
        ...s,
        topics: { ...s.topics, [a.topic.id]: a.topic },
        channels: a.addUnread && !a.topic.muted ? patchChannel(s, a.topic.channel_id, (c) => ({ ...c, unread: bump(c.unread, a.addUnread ?? 0) })) : s.channels,
      };
    case "muteChannel":
      return { ...s, channels: patchChannel(s, a.id, (c) => ({ ...c, muted: a.muted })) };
    case "open":
      return { ...s, conv: s.conv?.topicId === a.topicId ? { ...s.conv, live: [] } : { topicId: a.topicId, status: "loading", items: [], live: [], hasOlder: false, divider: null } };
    case "latest": {
      if (s.conv?.topicId !== a.topicId) return s;
      const first = s.conv.status !== "ok";
      const items = mergeMessages(a.page.items, s.conv.live);
      return {
        ...s,
        topics: { ...s.topics, [a.topicId]: (s.topics[a.topicId]?.last_message_id ?? 0) > a.topic.last_message_id ? s.topics[a.topicId] : a.topic },
        conv: { ...s.conv, status: "ok", items, live: [], hasOlder: a.page.has_more, divider: first ? (a.topic.unread > 0 ? a.topic.last_read_message_id : null) : s.conv.divider },
      };
    }
    case "older":
      if (s.conv?.topicId !== a.topicId) return s;
      return { ...s, conv: { ...s.conv, items: mergeMessages(a.page.items, s.conv.items), hasOlder: a.page.has_more } };
    case "convFailed":
      if (s.conv?.topicId !== a.topicId) return s;
      return { ...s, conv: { ...s.conv, status: a.gone ? "gone" : "error" } };
    case "message":
      return { ...s, conv: applyMessage(s.conv, a.message) };
    case "react": {
      // Cập nhật ngay trên màn hình; sự kiện từ máy chủ sau đó ghi đè bằng số đúng.
      if (!s.conv) return s;
      const f = (m: ChatMessage) => (m.uid === a.uid ? { ...m, reactions: setMine(m.reactions, a.emoji, a.on) } : m);
      return { ...s, conv: { ...s.conv, items: s.conv.items.map(f), live: s.conv.live.map(f) } };
    }
    case "event": {
      const { ev } = a;
      const m = ev.message;
      const t = s.topics[ev.topic.id];
      const next = { ...s, conv: m ? applyMessage(s.conv, m) : s.conv };
      if (!t) return next; // topic chưa biết: trang chat tải riêng rồi gửi action "topic"
      const isNew = ev.event === "chat.message.created" && m !== null && m.id > t.last_message_id;
      const counts = isNew && !a.seen && m.author_id !== a.me && m.status === "visible";
      next.topics = {
        ...s.topics,
        [t.id]: { ...t, title: ev.topic.title, resolved: ev.topic.resolved, last_message_id: Math.max(t.last_message_id, ev.topic.last_message_id), last_message_at: isNew ? m.created_at : t.last_message_at, unread: counts ? bump(t.unread, 1) : t.unread, ...(m && m.id >= t.last_message_id && m.status !== "pending" ? preview(m) : {}) },
      };
      if (counts && !t.muted) next.channels = patchChannel(s, t.channel_id, (c) => ({ ...c, unread: bump(c.unread, 1) }));
      return next;
    }
    case "read": {
      const t = s.topics[a.topicId];
      if (!t || a.upTo <= t.last_read_message_id) return s;
      return {
        ...s,
        topics: { ...s.topics, [t.id]: { ...t, unread: 0, last_read_message_id: a.upTo } },
        channels: t.muted || t.unread === 0 ? s.channels : patchChannel(s, t.channel_id, (c) => ({ ...c, unread: bump(c.unread, -t.unread) })),
      };
    }
    case "queue":
      return { ...s, outbox: [...s.outbox.filter((o) => o.key !== a.item.key), a.item] };
    case "sent":
      return { ...s, outbox: s.outbox.filter((o) => o.key !== a.key), conv: s.conv?.items.some((m) => m.uid === a.message.uid) ? s.conv : applyMessage(s.conv, a.message) }; // bản từ sự kiện mới hơn ack
    case "sendFailed":
      return { ...s, outbox: s.outbox.map((o) => (o.key === a.key ? { ...o, error: a.error } : o)) };
    case "discard":
      return { ...s, outbox: s.outbox.filter((o) => o.key !== a.key) };
  }
}

/** Topic của một kênh: chưa đọc (không tắt tiếng) lên trên, rồi mới nhất trước. */
export function topicsOf(s: ChatState, channelId: string): ChatTopic[] {
  const hot = (t: ChatTopic) => Number(t.unread > 0 && !t.muted);
  return Object.values(s.topics).filter((t) => t.channel_id === channelId).sort((a, b) => hot(b) - hot(a) || b.last_message_id - a.last_message_id);
}

/** `tail`: tin cuối của một cụm liên tiếp cùng người (nơi hiện giờ gửi). */
export interface Row { m: ChatMessage; day: string | null; unreadStart: boolean; compact: boolean; tail: boolean }

/** Văn bản thuần từ HTML đã sanitize (DOMParser không chạy script, không tải ảnh). */
export const plain = (html: string) => {
  const { body } = new DOMParser().parseFromString(html, "text/html");
  body.querySelectorAll("img").forEach((i) => i.replaceWith(`[Tệp: ${i.alt}]`)); // như dòng trích của máy chủ
  return body.textContent?.replace(/\s+/g, " ").trim() ?? "";
};

/** Dòng xem trước: chỉ tin công khai, cùng quy tắc với API. */
const preview = (m: ChatMessage) => (m.status === "visible" ? { last_author: m.author_name, last_excerpt: plain(m.body_html).slice(0, 120) } : { last_author: null, last_excerpt: null });
const dayOf = (d: Date) => d.toLocaleDateString("vi-VN", { weekday: "long", day: "2-digit", month: "2-digit", year: "numeric" });

/** Gộp tin liên tiếp của cùng người trong 5 phút; chèn mốc ngày và vạch chưa đọc. */
export function rows(items: ChatMessage[], divider: number | null, me: string): Row[] {
  let marked = divider === null;
  let prev: ChatMessage | null = null;
  let prevDay = "";
  const out: Row[] = items.map((m) => {
    const at = parseTime(m.created_at);
    const d = dayOf(at);
    const day = d === prevDay ? null : d;
    const unreadStart = !marked && m.id > (divider ?? 0) && m.author_id !== me;
    if (unreadStart) marked = true;
    const compact = !day && !unreadStart && prev !== null && prev.author_id === m.author_id && at.getTime() - parseTime(prev.created_at).getTime() < 300_000;
    prev = m;
    prevDay = d;
    return { m, day, unreadStart, compact, tail: true };
  });
  out.forEach((r, i) => { r.tail = !out[i + 1]?.compact; });
  return out;
}
