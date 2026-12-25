import { useEffect, useRef, useState } from "react";
import { Link } from "react-router-dom";
import { Icon } from "@/components/Icon";
import { Cover } from "@/components/Initials";
import { useCommunities, useUnread, useWhere } from "@/components/Shell";
import { cardCls, moreCls } from "@/components/ui/kit";
import type { MyCommunity } from "@/lib/api";
import { members } from "@/lib/labels";

/** Chuông (thông báo) và phong thư (tin nhắn) cạnh tên cộng đồng có tin mới; kèm chữ cho trình đọc màn hình. */
export function NewMark({ id }: { id: string }) {
  const u = useUnread()[id];
  if (!u) return null;
  return (
    <span className="flex shrink-0 gap-1 text-primary">
      {u.notifications > 0 && <span title="Có thông báo mới"><Icon name="bell" /><span className="sr-only">, có thông báo mới</span></span>}
      {u.messages > 0 && <span title="Có tin nhắn mới"><Icon name="mail" /><span className="sr-only">, có tin nhắn mới</span></span>}
    </span>
  );
}
/** Tên in đậm khi có tin mới. */
export const useNameWeight = () => { const u = useUnread(); return (id: string) => (u[id] ? "font-bold" : "font-medium"); };

/** Danh sách "Cộng đồng của tôi": cột trái từ lg, ngăn trượt ở màn hình nhỏ hơn và ở phòng trò chuyện. */
export function CommunityList() {
  const { cur } = useWhere();
  const res = useCommunities();
  const weight = useNameWeight();
  const nav = useRef<HTMLElement>(null);
  // Danh sách dài: đưa dòng đang mở vào tầm nhìn, chỉ cuộn khung chứa danh sách.
  useEffect(() => {
    const row = nav.current?.querySelector<HTMLElement>("[aria-current]");
    const pane = nav.current?.closest<HTMLElement>("[data-pane]");
    if (!row || !pane) return;
    const top = row.getBoundingClientRect().top - pane.getBoundingClientRect().top;
    if (top < 0 || top + row.offsetHeight > pane.clientHeight) pane.scrollTop += top - pane.clientHeight / 2;
  }, [cur, res]);
  return (
    <nav ref={nav} aria-label="Cộng đồng của tôi">
      {res === null && <p className="p-3 text-sm">Đang tải…</p>}
      {res?.state === "error" && <p className="p-3 text-sm">Không tải được danh sách cộng đồng.</p>}
      {res?.state === "ok" && res.items.length === 0 && <p className="p-3 text-sm">Chưa tham gia cộng đồng nào.</p>}
      <ul className="grid gap-0.5">
        {res?.state === "ok" && res.items.map((c) => (
          <li key={c.id}>
            <Link to={`/c/${c.id}`} title={c.name} aria-current={c.id === cur ? "true" : undefined} className={`flex min-h-12 items-center gap-3 rounded-xl px-2.5 py-1.5 text-sm leading-snug ${c.id === cur ? "bg-tint text-primary" : "hover:bg-soft"} ${weight(c.id)}`}>
              <Cover community={c} className="h-9 shrink-0 rounded-md" /><span className="line-clamp-2 min-w-0 flex-1 break-words">{c.name}</span><NewMark id={c.id} />
            </Link>
          </li>
        ))}
      </ul>
    </nav>
  );
}

/** Hàng thẻ trượt ngang ở trang tổng quan: vuốt trên điện thoại, nút trước/sau, Tab đi qua từng thẻ. */
export function CommunityRow({ items }: { items: MyCommunity[] }) {
  const weight = useNameWeight();
  const row = useRef<HTMLUListElement>(null);
  const [can, setCan] = useState({ back: false, next: false });
  useEffect(() => {
    const el = row.current;
    if (!el) return;
    const measure = () => setCan({ back: el.scrollLeft > 2, next: el.scrollLeft + el.clientWidth < el.scrollWidth - 2 });
    measure();
    el.addEventListener("scroll", measure, { passive: true });
    window.addEventListener("resize", measure);
    return () => { el.removeEventListener("scroll", measure); window.removeEventListener("resize", measure); };
  }, [items]);
  const move = (d: 1 | -1) => {
    const el = row.current;
    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    el?.scrollBy({ left: d * Math.max(256, el.clientWidth * 0.8), behavior: still ? "auto" : "smooth" });
  };
  // aria-disabled thay cho disabled: tới đầu hàng thì nút vẫn giữ tiêu điểm bàn phím.
  const btn = (d: 1 | -1, on: boolean, label: string) => (
    <button type="button" aria-label={label} aria-disabled={!on} aria-controls="my-row" onClick={() => { if (on) move(d); }} className={`flex max-[359px]:hidden h-9 w-9 items-center justify-center rounded-full border border-border bg-surface pointer-coarse:h-11 pointer-coarse:w-11 ${on ? "text-primary hover:bg-tint" : "text-muted opacity-50"}`}>
      <Icon name="arrow" className={`h-4 w-4 ${d < 0 ? "rotate-180" : ""}`} />
    </button>
  );
  return (
    <section aria-labelledby="my-communities" className="min-w-0">
      <div className="flex items-center gap-2">
        <h2 id="my-communities" className="mr-auto text-xl font-bold tracking-tight sm:text-2xl"><Link to="/groups" className="hover:text-primary">Cộng đồng của tôi</Link></h2>
        <Link to="/groups" className={`${moreCls} mr-1`}>Xem tất cả<span className="sr-only"> cộng đồng</span><Icon name="arrow" className="h-4 w-4" /></Link>
        {(can.back || can.next) && <>{btn(-1, can.back, "Các cộng đồng trước")}{btn(1, can.next, "Các cộng đồng sau")}</>}
      </div>
      {/* Lề âm bù phần đệm: đệm chừa chỗ cho viền tiêu điểm khỏi bị khung cuộn cắt. */}
      <ul id="my-row" ref={row} aria-label="Cộng đồng của tôi" className="row-scroll -mx-1 mt-2 flex snap-x gap-3 overflow-x-auto scroll-px-1 p-1">
        {items.map((c) => (
          <li key={c.id} className={`${cardCls} relative w-[15.5rem] shrink-0 snap-start overflow-hidden hover:border-primary has-focus-visible:outline-2 has-focus-visible:outline-primary`}>
            <Cover community={c} lazy className="w-full" />
            <div className="flex items-start gap-2 px-3.5 pt-2.5 pb-3">
              <div className="min-w-0 flex-1">
                <h3 className={`line-clamp-2 break-words text-[0.9375rem] leading-normal ${weight(c.id)}`}><Link to={`/c/${c.id}`} title={c.name} className="after:absolute after:inset-0 focus-visible:outline-none">{c.name}</Link></h3>
                <p className="mt-0.5 text-xs text-muted">{members(c.member_count)}</p>
              </div>
              <NewMark id={c.id} />
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}
