import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Icon } from "@/components/Icon";
import { Cover } from "@/components/Initials";
import { useCommunities, useTotal } from "@/components/Shell";
import { ErrorRetry, ListSkeleton } from "@/components/States";
import { call, type ChatInboxItem } from "@/lib/api";
import { lastChat } from "@/lib/lastChat";
import { relativeTime } from "@/lib/time";

/** Các cuộc trò chuyện còn tin chưa đọc ở mọi cộng đồng, rồi vài cuộc gần đây. Bấm một dòng thì tới đúng vạch "Tin chưa đọc". */
export function Inbox({ onPick }: { onPick?: () => void }) {
  const res = useCommunities();
  const total = useTotal("messages");
  const [items, setItems] = useState<ChatInboxItem[] | "error" | null>(null);
  const [version, setVersion] = useState(0);
  // Số trên phong thư đổi thì hỏi lại; danh sách cũ vẫn hiện trong lúc chờ.
  useEffect(() => {
    const ctl = new AbortController();
    void call<ChatInboxItem[]>("GET", "/api/chat/inbox", undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted) setItems(r.ok ? r.data : "error"); });
    return () => ctl.abort();
  }, [total, version]);
  if (res?.state === "ok" && res.items.length === 0) return <p className="px-3 py-3 text-sm">Bạn chưa tham gia cộng đồng nào nên chưa có phòng trò chuyện.</p>;
  if (items === null) return <ListSkeleton rows={3} label="Đang tải tin nhắn…" />;
  if (items === "error") return <ErrorRetry message="Không thể tải tin nhắn." onRetry={() => { setItems(null); setVersion((v) => v + 1); }} />;
  const communities = res?.state === "ok" ? res.items : [];
  const group = (id: string, title: string, list: ChatInboxItem[]) => list.length > 0 && (
    <>
      <p id={id} className="px-3 pt-3 pb-1 text-xs font-bold text-muted">{title}</p>
      <ul aria-labelledby={id}>
        {list.map((t) => {
          const c = communities.find((x) => x.id === t.community_id);
          return (
            <li key={t.id}>
              <Link to={`/c/${t.community_id}/chat/${t.channel_id}/${t.id}`} onClick={onPick} className="flex items-start gap-3 rounded-xl px-3 py-2.5 hover:bg-soft">
                {c && <Cover community={c} className="mt-0.5 h-9 shrink-0 rounded-md" />}
                <span className="min-w-0 flex-1">
                  <span className={`block break-words leading-snug ${t.unread > 0 ? "font-bold" : "font-medium"}`}>{t.title}</span>
                  <span className="line-clamp-2 break-words text-xs text-muted" title={c?.name}>{c ? `${c.name} · ` : ""}{t.channel_name}</span>
                  {t.last_excerpt && <span className={`mt-0.5 block truncate text-sm ${t.unread > 0 ? "" : "text-muted"}`}>{t.last_author}: {t.last_excerpt}</span>}
                </span>
                <span className="flex shrink-0 flex-col items-end gap-1 text-xs text-muted">
                  {relativeTime(t.last_message_at)}
                  {t.unread > 0 && <span className="min-w-6 rounded-full bg-primary px-2 text-center font-semibold leading-6 text-on-primary">{t.unread > 99 ? "99+" : t.unread}<span className="sr-only"> tin chưa đọc</span></span>}
                </span>
              </Link>
            </li>
          );
        })}
      </ul>
    </>
  );
  const unread = items.filter((t) => t.unread > 0);
  const room = communities.find((c) => c.id === lastChat.get()) ?? communities[0];
  return (
    <>
      {unread.length === 0 && <p className="px-3 py-3 text-sm">Không có tin nhắn chưa đọc.</p>}
      {group("inbox-new", "Chưa đọc", unread)}
      {group("inbox-old", "Gần đây", items.filter((t) => t.unread === 0))}
      {room && <Link to={`/c/${room.id}/chat`} onClick={onPick} className="mt-2 flex min-h-11 items-center gap-2 rounded-xl px-3 text-sm font-medium text-primary hover:bg-soft"><Icon name="chat" />Vào phòng trò chuyện</Link>}
    </>
  );
}
