import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Initials } from "@/components/Initials";
import { cardCls, h2Cls, KindBadge } from "@/components/ui/kit";
import { call, type Highlights as Data } from "@/lib/api";

function Box({ id, title, note, children }: { id: string; title: string; note?: string; children: React.ReactNode }) {
  return <section aria-labelledby={id} className={`${cardCls} p-5`}><h2 id={id} className={h2Cls}>{title}</h2>{note && <p className="text-xs text-muted">{note}</p>}<div className="mt-3">{children}</div></section>;
}

/** Lỗi tải thì trả về null và các khối tự ẩn: đây là phần phụ, nội dung chính vẫn dùng được. */
export function useHighlights(community?: string): Data | null {
  const [h, setH] = useState<Data | null>(null);
  useEffect(() => {
    const ctl = new AbortController();
    void call<Data>("GET", `/api/feed/highlights${community ? `?community_id=${community}` : ""}`, undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setH(r.data); });
    return () => ctl.abort();
  }, [community]);
  return h;
}

/** Nội dung nổi bật; chỉ hiện khối có dữ liệu. */
export function Highlights({ h }: { h: Data }) {
  return (
    <>
      {h.hot.length > 0 && (
        <Box id="hl-hot" title="Đang sôi nổi">
          <ul className="divide-y divide-border">
            {h.hot.map((d) => (
              <li key={d.id} className="relative flex items-start gap-3 py-3 text-sm hover:text-primary">
                <KindBadge kind={d.kind} />
                <div className="min-w-0"><Link to={d.kind === "question" ? `/q/${d.id}` : `/t/${d.id}`} className="line-clamp-2 break-words font-medium leading-snug after:absolute after:inset-0">{d.title}</Link><span className="text-xs text-muted">{d.reply_count} trả lời</span></div>
              </li>
            ))}
          </ul>
        </Box>
      )}
      {h.contributors.length > 0 && (
        <Box id="hl-people" title="Thành viên tích cực" note="Số câu hỏi, trả lời và bài viết trong 30 ngày">
          <ol className="divide-y divide-border">
            {h.contributors.map((c) => (
              <li key={c.user_id} className="flex items-center gap-3 py-2.5 text-sm">
                <Initials id={c.user_id} name={c.display_name} className="!h-9 !w-9 !text-xs" />
                <span className="min-w-0 flex-1 break-words font-medium">{c.display_name}</span>
                <span className="shrink-0 text-lg font-bold">{c.contributions}<span className="sr-only"> đóng góp</span></span>
              </li>
            ))}
          </ol>
        </Box>
      )}
      {h.tags.length > 0 && (
        <Box id="hl-tags" title="Thẻ nổi bật">
          <ul className="flex flex-wrap gap-2">
            {h.tags.map((t) => <li key={t.community_id + t.slug}><Link to={`/c/${t.community_id}?tag=${encodeURIComponent(t.slug)}`} className="flex min-h-8 items-center rounded-xl bg-tint px-3 text-sm font-medium text-primary hover:underline">{t.name}<span className="sr-only">, {t.questions} câu hỏi</span></Link></li>)}
          </ul>
        </Box>
      )}
    </>
  );
}
