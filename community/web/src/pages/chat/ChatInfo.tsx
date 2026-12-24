import { useMemo } from "react";
import { Link } from "react-router-dom";
import { Icon } from "@/components/Icon";
import { Cover, Initials } from "@/components/Initials";
import { cardCls } from "@/components/ui/kit";
import type { ChatMessage, MyCommunity } from "@/lib/api";
import { fileUrl, type FileRef } from "@/lib/files";
import { describe, members } from "@/lib/labels";
import { scanText, useScan } from "@/lib/scan";

/** Tệp nằm trong HTML đã được máy chủ sanitize. DOMParser không chạy script và không tải ảnh. */
function filesOf(items: ChatMessage[]): FileRef[] {
  const out = new Map<string, FileRef>();
  for (const m of items) {
    if (!m.body_html.includes("/api/attachments/")) continue;
    const doc = new DOMParser().parseFromString(m.body_html, "text/html");
    for (const e of doc.querySelectorAll('a[href^="/api/attachments/"], img[src^="/api/attachments/"]')) {
      const image = e.tagName === "IMG" || e.querySelector("img") !== null;
      const id = (e.getAttribute("href") ?? e.getAttribute("src") ?? "").slice("/api/attachments/".length);
      const name = (e.getAttribute("alt") ?? e.querySelector("img")?.getAttribute("alt") ?? e.textContent ?? "").trim();
      if (/^[\w-]+$/.test(id) && !out.has(id)) out.set(id, { id, image, name: name || (image ? "Ảnh" : "Tệp PDF") });
    }
  }
  return [...out.values()].reverse();
}

function FileRow({ f }: { f: FileRef }) {
  const blocked = scanText(useScan(f.image ? null : f.id));
  return (
    <li className="relative flex items-center gap-3 rounded-xl border border-border p-2.5 text-sm">
      <span className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-lg text-xs font-bold ${f.image ? "bg-tint text-primary" : "bg-[#b0222d] text-white"}`}>{f.image ? "ẢNH" : "PDF"}</span>
      <span className="min-w-0 flex-1">
        {blocked ? <span className="block truncate font-medium">{f.name}</span> : <a href={fileUrl(f.id)} className="block truncate font-medium after:absolute after:inset-0 after:rounded-xl hover:text-primary">{f.name}</a>}
        {blocked && <span className="block text-xs text-muted">{blocked}</span>}
      </span>
    </li>
  );
}

/** Khung bên phải. Danh sách tên thành viên và kho tệp chưa có API, nên chỉ tổng hợp từ các tin đang tải và ghi rõ như vậy. */
export function ChatInfo({ community, items, onClose }: { community: MyCommunity; items: ChatMessage[]; onClose: () => void }) {
  const files = useMemo(() => filesOf(items), [items]);
  const people = useMemo(() => [...new Map(items.map((m) => [m.author_id, m.author_name])).entries()], [items]);
  return (
    <aside id="chat-info" aria-label="Thông tin cuộc trò chuyện" className={`${cardCls} absolute inset-y-0 right-0 z-10 w-full max-w-sm overflow-y-auto p-4 max-xl:shadow-lg max-lg:rounded-none lg:inset-y-4 lg:right-8 xl:static xl:w-[18rem] xl:shrink-0 2xl:w-[22rem]`}>
      <div className="mb-2 flex justify-end xl:hidden"><button type="button" onClick={onClose} className="flex h-11 w-11 items-center justify-center rounded-xl hover:bg-soft"><Icon name="close" /><span className="sr-only">Đóng thông tin</span></button></div>
      <Cover community={community} className="aspect-[2.3/1] w-full rounded-xl" />
      <h2 className="mt-4 break-words text-xl font-bold leading-snug"><Link to={`/c/${community.id}`} className="hover:text-primary">{community.name}</Link></h2>
      <p className="mt-1 text-sm text-muted">{members(community.member_count)} · {describe(community)}</p>
      <div className="mt-5 border-t border-border pt-4">
        <h3 className="font-bold">Người tham gia</h3>
        <p className="text-xs text-muted">Trong các tin đang hiện</p>
        {people.length === 0 ? <p className="mt-2 text-sm text-muted">Chưa có ai.</p> : (
          <ul className="mt-3 grid gap-2.5">{people.map(([id, name]) => <li key={id} className="flex items-center gap-3 text-sm"><Initials id={id} name={name} className="!h-9 !w-9 !text-xs" /><span className="min-w-0 break-words font-medium">{name}</span></li>)}</ul>
        )}
      </div>
      <div className="mt-5 border-t border-border pt-4">
        <h3 className="font-bold">Tệp đã chia sẻ</h3>
        <p className="text-xs text-muted">Trong các tin đang hiện</p>
        {files.length === 0 ? <p className="mt-2 text-sm text-muted">Chưa có tệp nào.</p> : <ul className="mt-3 grid gap-2">{files.map((f) => <FileRow key={f.id} f={f} />)}</ul>}
      </div>
    </aside>
  );
}
