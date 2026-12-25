import { useState } from "react";
import { GroupCard } from "@/components/GroupCard";
import { Inbox } from "@/components/Inbox";
import { useCommunities } from "@/components/Shell";
import { Empty, ErrorRetry, ListSkeleton } from "@/components/States";
import { cardCls, fieldCls, h1Cls, Page } from "@/components/ui/kit";

/** So khớp không phân biệt dấu và hoa thường ("rui ro" khớp "Rủi ro"). */
const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").replace(/đ/gi, "d").toLowerCase();

export function GroupsPage() {
  const res = useCommunities();
  const [q, setQ] = useState("");
  const items = res?.state === "ok" ? res.items : [];
  const shown = items.filter((c) => fold(c.name).includes(fold(q.trim())));
  return (
    <section aria-labelledby="groups-title" className="lg:pt-1">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div><h1 id="groups-title" className={h1Cls}>Chọn một cộng đồng</h1><p className="mt-1 text-sm text-muted">Mỗi khóa học bạn ghi danh trên LMS có một cộng đồng riêng.</p></div>
        {items.length > 3 && <div className="w-full sm:w-72"><label htmlFor="g-filter" className="mb-1 block text-sm font-medium">Lọc theo tên</label><input id="g-filter" type="search" value={q} onChange={(e) => setQ(e.target.value)} className={`${fieldCls} min-h-11 w-full px-3`} /></div>}
      </div>
      {res === null && <ListSkeleton rows={3} label="Đang tải cộng đồng…" />}
      {res?.state === "error" && <ErrorRetry message="Không thể tải danh sách cộng đồng." onRetry={() => window.location.reload()} />}
      {res?.state === "ok" && items.length === 0 && <Empty>Bạn chưa tham gia cộng đồng nào. Ghi danh một khóa học trên LMS để bắt đầu.</Empty>}
      {items.length > 0 && shown.length === 0 && <Empty>Không có cộng đồng nào khớp “{q}”.</Empty>}
      <ul aria-label="Các cộng đồng" className="mt-5 grid gap-4 sm:grid-cols-2 lg:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4">{shown.map((c) => <GroupCard key={c.id} c={c} />)}</ul>
    </section>
  );
}

/** Mục "Tin nhắn" trong menu ở màn hình nhỏ: cùng danh sách với nút phong thư. */
export function MessagesPage() {
  return (
    <Page labelledby="m-title">
      <h1 id="m-title" className={h1Cls}>Tin nhắn</h1>
      <div className={`${cardCls} mt-5 p-2`}><Inbox /></div>
    </Page>
  );
}
