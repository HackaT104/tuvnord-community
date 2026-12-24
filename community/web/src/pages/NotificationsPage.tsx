import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Initials } from "@/components/Initials";
import { Button } from "@/components/ui/button";
import { cardCls, h1Cls, Page } from "@/components/ui/kit";
import { relativeTime } from "@/lib/time";
import { call, type NotificationPageData, type NotificationView } from "@/lib/api";

/** Văn bản thuần (React escape); tiêu đề/tên do người dùng nhập nên KHÔNG dùng dangerouslySetInnerHTML. */
export function describe(n: NotificationView): string {
  const who = n.actor_name ?? "Ai đó";
  const more = n.count > 1 ? ` (và ${n.count - 1} hoạt động khác)` : "";
  switch (n.type) {
    case "answer": return `${who} đã trả lời câu hỏi của bạn "${n.title}"${more}`;
    case "comment": return `${who} đã bình luận trong "${n.title}"${more}`;
    case "accepted": return `Câu trả lời của bạn được chấp nhận trong "${n.title}"`;
    case "mention": return `${who} đã nhắc đến bạn trong ${n.object_kind === "chat_topic" ? "cuộc trò chuyện " : ""}"${n.title}"${n.count > 1 ? ` (${n.count} lần)` : ""}`;
    case "topic_reply": return `${who} đã trả lời chủ đề của bạn "${n.title}"${more}`;
    case "post_reply": return `${who} đã trả lời bài của bạn trong "${n.title}"${more}`;
    case "new_question": return `Câu hỏi mới: "${n.title}"`;
    case "moderated_hide": return `Nội dung của bạn trong "${n.title}" đã bị ẩn bởi điều hành viên`;
    case "moderated_remove": return `Nội dung của bạn trong "${n.title}" đã bị gỡ bởi điều hành viên`;
    case "moderated_restore": return `Nội dung của bạn trong "${n.title}" đã được khôi phục`;
    case "moderated_approve": return `Nội dung của bạn trong "${n.title}" đã được duyệt`;
    case "moderated_reject": return `Nội dung của bạn trong "${n.title}" không được duyệt`;
    case "file_blocked": return `Tệp PDF của bạn trong "${n.title}" bị chặn khi kiểm tra an toàn. Người khác không tải được tệp này`;
    case "file_infected": return `Phát hiện virus trong tệp đính kèm ở "${n.title}". Tệp đã bị chặn`;
    case "new_topic": return `Chủ đề mới: "${n.title}"`;
    default: return `Có hoạt động mới trong "${n.title}"${more}`;
  }
}

const link = (n: NotificationView) =>
  n.object_kind === "topic" ? `/t/${n.object_id}` : n.object_kind === "chat_topic" ? `/chat-topics/${n.object_id}` : `/q/${n.object_id}`;

export function NotificationsPage() {
  const [unreadOnly, setUnreadOnly] = useState(false);
  return <Inbox key={String(unreadOnly)} unreadOnly={unreadOnly} setUnreadOnly={setUnreadOnly} />;
}

function Inbox({ unreadOnly, setUnreadOnly }: { unreadOnly: boolean; setUnreadOnly: (v: boolean) => void }) {
  const [page, setPage] = useState<NotificationPageData | "error" | null>(null);
  const [version, setVersion] = useState(0);
  useEffect(() => {
    const ctl = new AbortController();
    void call<NotificationPageData>("GET", `/api/notifications?limit=20${unreadOnly ? "&unread=true" : ""}`, undefined, { signal: ctl.signal }).then((r) => {
      if (!ctl.signal.aborted) setPage(r.ok ? r.data : "error");
    });
    return () => ctl.abort();
  }, [unreadOnly, version]);

  const more = () => {
    if (page === null || page === "error" || page.next_before == null) return;
    void call<NotificationPageData>("GET", `/api/notifications?limit=20&before=${page.next_before}${unreadOnly ? "&unread=true" : ""}`).then((r) => {
      if (r.ok) setPage((cur) => (cur && cur !== "error" ? { ...r.data, items: [...cur.items, ...r.data.items] } : r.data));
    });
  };
  const readAll = () => void call("POST", "/api/notifications/read-all").then(() => setVersion((v) => v + 1));
  const markRead = (id: number) => void call("POST", `/api/notifications/${id}/read`);

  return (
    <Page labelledby="n-title">
      <h1 id="n-title" className={h1Cls}>Thông báo</h1>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={unreadOnly} onChange={(e) => setUnreadOnly(e.target.checked)} /> Chỉ chưa đọc
        </label>
        <Button variant="secondary" onClick={readAll}>Đánh dấu tất cả đã đọc</Button>
      </div>
      {page === null && <p role="status" className="mt-6 text-muted">Đang tải…</p>}
      {page === "error" && <p role="alert" className="mt-6 text-danger">Không thể tải thông báo.</p>}
      {page !== null && page !== "error" && (
        page.items.length === 0 ? <p className="mt-6 text-muted">Không có thông báo mới.</p> : (
          <ul className={`${cardCls} mt-5 divide-y divide-border overflow-hidden`}>
            {page.items.map((n) => (
              <li key={n.id} className={`relative flex items-start gap-3 px-4 py-3.5 hover:bg-soft ${n.read ? "" : "bg-tint/50"}`}>
                <Initials id={n.actor_id ?? n.community_id} person={!!n.actor_id} name={n.actor_name ?? "TUV NORD"} />
                <div className="min-w-0 flex-1">
                  <Link to={link(n)} className={`break-words leading-snug after:absolute after:inset-0 ${n.read ? "" : "font-semibold"}`} onClick={() => markRead(n.id)}>{describe(n)}</Link>
                  <p className="mt-0.5 text-xs text-muted">{relativeTime(n.created_at)}{!n.read && <span className="font-medium text-primary"> · Chưa đọc</span>}</p>
                </div>
              </li>
            ))}
          </ul>
        )
      )}
      {page !== null && page !== "error" && page.next_before != null && <Button className="mt-4" variant="secondary" onClick={more}>Tải thêm</Button>}
    </Page>
  );
}
