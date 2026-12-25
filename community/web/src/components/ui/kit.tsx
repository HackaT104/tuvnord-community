import { Link } from "react-router-dom";
import { Icon } from "@/components/Icon";
import { Initials } from "@/components/Initials";

/** Khối dùng chung của giao diện: thẻ, tiêu đề có chân, dòng tác giả, thẻ chủ đề, dải số liệu, nút chọn liền nhau. */
export const cardCls = "rounded-2xl border border-border bg-surface";
export const h1Cls = "text-2xl font-bold leading-snug tracking-tight break-words";
export const h2Cls = "text-lg font-bold tracking-tight";
/** Liên kết "xem tất cả" ở góc phải tiêu đề khối. */
export const moreCls = "inline-flex min-h-9 items-center gap-1.5 text-sm font-medium text-primary hover:underline pointer-coarse:min-h-11";
/** Bề rộng cột trái "Cộng đồng của tôi", dùng chung cho cột và nhãn ở thanh phía trên nó. */
export const columnCls = "lg:w-[17rem] lg:shrink-0 xl:w-[20rem]";
export const fieldCls = "rounded-xl border border-border-strong bg-surface";

/** Trang thường (không chia khung). */
export function Page({ children, labelledby }: { children: React.ReactNode; labelledby: string }) {
  return <section aria-labelledby={labelledby} className="mx-auto max-w-[960px] px-3 py-6 sm:px-4 lg:px-8">{children}</section>;
}

export function Byline({ id, name, children, right }: { id: string; name: string; children?: React.ReactNode; right?: React.ReactNode }) {
  return (
    <div className="flex min-w-0 items-center gap-3">
      <Initials id={id} name={name} />
      <div className="min-w-0 flex-1 leading-snug"><p className="break-words text-sm font-semibold">{name}</p>{children && <p className="break-words text-xs text-muted">{children}</p>}</div>
      {right}
    </div>
  );
}

export function Tags({ tags }: { tags: { slug: string; name: string }[] }) {
  if (tags.length === 0) return null;
  return <ul aria-label="Thẻ" className="mt-3 flex flex-wrap gap-2 text-xs font-medium">{tags.map((t) => <li key={t.slug} className="rounded-full bg-tint px-3 py-1 text-primary">{t.name}</li>)}</ul>;
}

export const KindBadge = ({ kind }: { kind: string }) => <span className="shrink-0 rounded-md bg-soft px-2 py-1 text-xs font-medium text-muted">{kind === "question" ? "Câu hỏi" : "Thảo luận"}</span>;

export function Stats({ items }: { items: [string, number][] }) {
  return (
    <dl className={`${cardCls} grid grid-cols-3 divide-x divide-border py-4 text-center`}>
      {items.map(([label, n]) => <div key={label} className="flex flex-col-reverse px-2"><dt className="text-xs text-muted">{label}</dt><dd className="text-2xl font-bold">{n.toLocaleString("vi-VN")}</dd></div>)}
    </dl>
  );
}

export function Segmented<T extends string>({ label, options, value, onChange }: { label: string; options: readonly (readonly [T, string])[]; value: T; onChange: (v: T) => void }) {
  return (
    <div role="group" aria-label={label} className="inline-flex max-w-full flex-wrap rounded-xl border border-border bg-surface p-1">
      {options.map(([v, text]) => (
        <button key={v} type="button" aria-pressed={v === value} onClick={() => { if (v !== value) onChange(v); }}
          className={`min-h-9 rounded-lg px-3 text-sm pointer-coarse:min-h-11 ${v === value ? "bg-tint font-semibold text-primary" : "hover:bg-soft"}`}>{text}</button>
      ))}
    </div>
  );
}

export interface RowData { to: string; title: string; author_id: string; author_name: string; meta: string[]; accepted?: boolean; pinned?: boolean }
/** Một dòng trong danh sách câu hỏi, chủ đề; cả dòng bấm được. Mọi chuỗi là văn bản thuần (React escape). */
export function Row({ r, active }: { r: RowData; active: boolean }) {
  return (
    <li className={`relative flex gap-3 px-3.5 py-3 ${active ? "bg-tint" : "hover:bg-soft"}`}>
      <Initials id={r.author_id} name={r.author_name} />
      <div className="min-w-0 flex-1">
        <Link to={r.to} aria-current={active ? "page" : undefined} className={`line-clamp-2 break-words text-[0.9375rem] font-medium leading-snug after:absolute after:inset-0 ${active ? "text-primary" : ""}`}>{r.pinned && <span className="text-primary">Ghim · </span>}{r.title}</Link>
        <div role="group" aria-label="Thống kê" className="mt-1 text-xs leading-relaxed text-muted">
          {[r.author_name, ...r.meta].filter(Boolean).join(" · ")}
          {r.accepted && <span className="font-medium text-success"> · <Icon name="check" className="inline h-3.5 w-3.5" /> Có đáp án</span>}
        </div>
      </div>
    </li>
  );
}
