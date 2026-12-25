import type { components } from "./api-types";

/** Kiểu sinh từ OpenAPI (npm run gen:api); không tự khai báo tay. */
export type Me = components["schemas"]["MeResponse"];
export type QuestionView = components["schemas"]["QuestionView"];
export type MyCommunity = components["schemas"]["MyCommunity"];

export type MeResult = { state: "anonymous" } | { state: "authenticated"; me: Me } | { state: "error" };

/** Cùng origin với API; cookie phiên HttpOnly do trình duyệt tự gửi. */
export async function fetchMe(signal?: AbortSignal): Promise<MeResult> {
  try {
    const res = await fetch("/api/me", { credentials: "same-origin", signal });
    if (res.status === 401) return { state: "anonymous" };
    if (!res.ok) return { state: "error" };
    return { state: "authenticated", me: (await res.json()) as Me };
  } catch {
    return { state: "error" };
  }
}

export type CommunitiesResult = { state: "ok"; items: MyCommunity[] } | { state: "error" };

export async function fetchCommunities(signal?: AbortSignal): Promise<CommunitiesResult> {
  try {
    const res = await fetch("/api/communities", { credentials: "same-origin", signal });
    if (!res.ok) return { state: "error" };
    return { state: "ok", items: (await res.json()) as MyCommunity[] };
  } catch {
    return { state: "error" };
  }
}

export type QuestionSummary = components["schemas"]["QuestionSummary"];
export type QuestionPage = components["schemas"]["QuestionPage"];
export type AnswerView = components["schemas"]["AnswerView"];
export type CommentView = components["schemas"]["CommentView"];

export type ApiResult<T> = { ok: true; data: T } | { ok: false; status: number; message: string };

/** Gọi API cùng origin; trình duyệt tự gửi cookie phiên và header Origin (server kiểm tra Origin cho mọi thao tác ghi). */
export async function call<T>(method: string, url: string, body?: unknown, opts?: { signal?: AbortSignal; idempotencyKey?: string }): Promise<ApiResult<T>> {
  try {
    const headers: Record<string, string> = {};
    if (body !== undefined) headers["content-type"] = "application/json";
    if (opts?.idempotencyKey) headers["idempotency-key"] = opts.idempotencyKey;
    const res = await fetch(url, {
      method,
      credentials: "same-origin",
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: opts?.signal,
    });
    if (res.status === 204) return { ok: true, data: undefined as T };
    const text = await res.text();
    const json: unknown = text ? JSON.parse(text) : null;
    if (!res.ok) {
      const msg = (json as { message?: string } | null)?.message;
      return { ok: false, status: res.status, message: msg ?? "Đã xảy ra lỗi" };
    }
    return { ok: true, data: json as T };
  } catch {
    return { ok: false, status: 0, message: "Không thể kết nối máy chủ" };
  }
}

export const newKey = () => crypto.randomUUID();

export type MyVotes = components["schemas"]["MyVotes"];
export type VoteResult = components["schemas"]["VoteResult"];
export type TagItem = components["schemas"]["TagItem"];

export type CategoryView = components["schemas"]["CategoryView"];
export type ManagedCommunity = components["schemas"]["ManagedCommunity"];
export type TopicSummary = components["schemas"]["TopicSummary"];
export type TopicPageData = components["schemas"]["TopicPage"];
export type TopicView = components["schemas"]["TopicView"];
export type PostView = components["schemas"]["PostView"];
export type PostPageData = components["schemas"]["PostPage"];
export type LikeResult = components["schemas"]["LikeResult"];
export type TopicState = components["schemas"]["TopicState"];
export type SearchPageData = components["schemas"]["SearchPage"];
export type SimilarQuestion = components["schemas"]["SimilarQuestion"];

export type NotificationView = components["schemas"]["NotificationView"];
export type CommunityUnread = components["schemas"]["CommunityUnread"];
export type NotificationPageData = components["schemas"]["NotificationPage"];

export type ReviewQueueData = components["schemas"]["ReviewQueue"];
export type ReviewItemView = components["schemas"]["ReviewItemView"];
export type ModlogPageData = components["schemas"]["ModlogPage"];

export type FeedItem = components["schemas"]["FeedItem"];
export type FeedPage = components["schemas"]["FeedPage"];
export type Highlights = components["schemas"]["Highlights"];
export type ChannelView = components["schemas"]["ChannelView"];
export type ChatTopic = components["schemas"]["ChatTopicView"];
export type ChatInboxItem = components["schemas"]["ChatInboxItem"];
export type ChatTopicPage = components["schemas"]["ChatTopicPage"];
export type ChatMessage = components["schemas"]["ChatMessageView"];
export type ChatMessagePage = components["schemas"]["ChatMessagePage"];
export type WsTicket = components["schemas"]["WsTicket"];
/** Khung `event` của WebSocket (docs/REALTIME_PROTOCOL.md); không nằm trong OpenAPI nên khai báo tay. */
export interface ChatEvent {
  type: "event";
  id: string;
  event: "chat.message.created" | "chat.message.changed" | "chat.topic.changed";
  community_id: string;
  channel_id: string;
  topic: { id: string; title: string; resolved: boolean; last_message_id: number };
  message: ChatMessage | null;
}
