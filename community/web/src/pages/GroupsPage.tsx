import { useState } from "react";
import { Navigate } from "react-router-dom";
import { GroupCard } from "@/components/GroupCard";
import { useCommunities } from "@/components/Shell";
import { Empty, ErrorRetry, ListSkeleton } from "@/components/States";
import { fieldCls, h1Cls } from "@/components/ui/kit";
import { lastChat } from "@/lib/lastChat";

/** So khớp không phân biệt dấu và hoa thường ("rui ro" khớp "Rủi ro"). */
const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").replace(/đ/gi, "d").toLowerCase();

export function GroupsPage() {
  const res = useCommunities();
  const [q, setQ] = useState("");
  const items = res?.state === "ok" ? res.items : [];
  const shown = items.filter((c) => fold(c.name).includes(fold(q.trim())));
  return (
    <section aria-labelledby="groups-title" className="mx-auto max-w-[1536px] px-3 py-6 sm:px-4 lg:px-8">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div><h1 id="groups-title" className={h1Cls}>Cộng đồng của tôi</h1><p className="mt-1 text-sm text-muted">Mỗi khóa học bạn ghi danh trên LMS có một cộng đồng riêng.</p></div>
        {items.length > 3 && <div className="w-full sm:w-72"><label htmlFor="g-filter" className="mb-1 block text-sm font-medium">Lọc theo tên</label><input id="g-filter" type="search" value={q} onChange={(e) => setQ(e.target.value)} className={`${fieldCls} min-h-11 w-full px-3`} /></div>}
      </div>
      {res === null && <ListSkeleton rows={3} label="Đang tải cộng đồng…" />}
      {res?.state === "error" && <ErrorRetry message="Không thể tải danh sách cộng đồng." onRetry={() => window.location.reload()} />}
      {res?.state === "ok" && items.length === 0 && <Empty>Bạn chưa tham gia cộng đồng nào. Ghi danh một khóa học trên LMS để bắt đầu.</Empty>}
      {items.length > 0 && shown.length === 0 && <Empty>Không có cộng đồng nào khớp “{q}”.</Empty>}
      <ul aria-label="Các cộng đồng" className="mt-5 grid gap-4 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">{shown.map((c) => <GroupCard key={c.id} c={c} />)}</ul>
    </section>
  );
}

/** "Tin nhắn" trên thanh chính: mở phòng trò chuyện của cộng đồng vừa dùng gần nhất. */
export function MessagesPage() {
  const res = useCommunities();
  if (res === null) return <div className="px-4"><ListSkeleton label="Đang mở trò chuyện…" /></div>;
  if (res.state === "error") return <div className="px-4"><ErrorRetry message="Không thể tải danh sách cộng đồng." onRetry={() => window.location.reload()} /></div>;
  const last = lastChat.get();
  const c = res.items.find((x) => x.id === last) ?? res.items[0];
  if (!c) return <div className="px-4"><h1 className={`${h1Cls} mt-6`}>Tin nhắn</h1><Empty>Bạn chưa tham gia cộng đồng nào nên chưa có phòng trò chuyện.</Empty></div>;
  return <Navigate replace to={`/c/${c.id}/chat`} />;
}
