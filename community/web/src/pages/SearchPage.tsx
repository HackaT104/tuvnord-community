import { useEffect, useState } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { Button } from "@/components/ui/button";
import { cardCls, h1Cls, Page } from "@/components/ui/kit";
import { call, type SearchPageData } from "@/lib/api";

const KIND_LABEL: Record<string, string> = { question: "Câu hỏi", answer: "Câu trả lời", topic: "Chủ đề", post: "Bài diễn đàn" };

/** Chỉ <mark> do server chèn; mọi ký tự gốc đã bị escape ở server (xem services::search::highlight). */
function Safe({ html, className }: { html: string; className?: string }) {
  return <span className={className} dangerouslySetInnerHTML={{ __html: html }} />;
}

function target(i: SearchPageData["items"][number]): string {
  if (i.kind === "topic" || i.kind === "post") return `/t/${i.topic_id}${i.post_number ? `#post-${i.post_number}` : ""}`;
  return `/q/${i.question_id ?? i.id}`;
}

export function SearchPage() {
  const [params, setParams] = useSearchParams();
  const q = params.get("q") ?? "";
  const c = params.get("c") ?? "";
  const [input, setInput] = useState(q);
  const [res, setRes] = useState<{ q: string; c: string; data: SearchPageData } | "error" | "invalid" | null>(null);

  useEffect(() => {
    if (!q.trim()) return;
    const ctl = new AbortController();
    const url = `/api/search?q=${encodeURIComponent(q)}${c ? `&community_id=${c}` : ""}`;
    void call<SearchPageData>("GET", url, undefined, { signal: ctl.signal }).then((r) => {
      if (ctl.signal.aborted) return;
      setRes(r.ok ? { q, c, data: r.data } : r.status === 422 ? "invalid" : "error");
    });
    return () => ctl.abort();
  }, [q, c]);

  const current = res !== null && typeof res === "object" && res.q === q && res.c === c ? res.data : null;
  const loading = q.trim() !== "" && res === null;
  return (
    <Page labelledby="s-title">
      <h1 id="s-title" className={h1Cls}>Tìm kiếm</h1>
      <form role="search" aria-label="Tìm kiếm nâng cao" className="mt-4 flex gap-2" onSubmit={(e) => { e.preventDefault(); setRes(null); setParams(c ? { q: input, c } : { q: input }); }}>
        <label htmlFor="s-q" className="sr-only">Từ khóa</label>
        <input id="s-q" value={input} maxLength={200} onChange={(e) => setInput(e.target.value)} placeholder='Ví dụ: kiem toan tag:iso-27001 is:answered'
          className="min-w-0 flex-1 rounded-full border border-border-strong bg-soft px-5" />
        <Button type="submit">Tìm</Button>
      </form>
      <p className="mt-2 text-sm text-muted">Gõ có dấu hay không dấu đều được. Cú pháp: <code>tag:slug</code>, <code>user:"Tên"</code>, <code>is:answered</code>, <code>is:unanswered</code>.</p>
      {loading && <p role="status" className="mt-6 text-muted">Đang tìm…</p>}
      {res === "invalid" && <p role="alert" className="mt-6 text-danger">Truy vấn không hợp lệ (rỗng, quá 200 ký tự hoặc quá 8 từ khóa).</p>}
      {res === "error" && <p role="alert" className="mt-6 text-danger">Không thể tìm kiếm lúc này.</p>}
      {current && current.items.length === 0 && <p className="mt-6 text-muted">Không có kết quả phù hợp.</p>}
      {current && current.items.length > 0 && (
        <ul className={`${cardCls} mt-6 divide-y divide-border overflow-hidden`}>
          {current.items.map((i) => (
            <li key={`${i.kind}-${i.id}`} className="px-5 py-4">
              <div className="mb-1 text-xs font-medium text-muted">{KIND_LABEL[i.kind] ?? i.kind}</div>
              <Link to={target(i)} className="font-semibold text-text hover:text-primary hover:underline"><Safe html={i.title_html} /></Link>
              {i.snippet_html && <p className="mt-1 text-sm"><Safe html={i.snippet_html} /></p>}
            </li>
          ))}
        </ul>
      )}
    </Page>
  );
}
