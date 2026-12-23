import { useCallback, useEffect, useState } from "react";
import { Link, useLocation, useNavigate, useParams } from "react-router-dom";
import { Composer } from "@/components/Composer";
import { Icon } from "@/components/Icon";
import { Empty, ErrorRetry, ListSkeleton } from "@/components/States";
import { Button } from "@/components/ui/button";
import { cardCls, fieldCls, h1Cls, Row } from "@/components/ui/kit";
import { call, type ApiResult, type TagItem, type QuestionPage, type QuestionSummary } from "@/lib/api";
import { relativeTime } from "@/lib/time";

/** Khung danh sách bên trái của Hỏi & Đáp. `index` ⇒ đây là trang chính nên tiêu đề là h1. */
export function QuestionList({ id, tag, index }: { id: string; tag: string; index: boolean }) {
  const nav = useNavigate();
  const { pathname } = useLocation();
  const [items, setItems] = useState<QuestionSummary[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [state, setState] = useState<"loading" | "ok" | "error" | "notfound">("loading");
  const [more, setMore] = useState(false);
  const [tags, setTags] = useState<TagItem[]>([]);
  const [version, setVersion] = useState(0);

  const apply = useCallback((cur: string | null, r: ApiResult<QuestionPage>) => {
    if (!r.ok) { setState(r.status === 404 ? "notfound" : "error"); return; }
    setItems((prev) => (cur ? [...prev, ...r.data.items] : r.data.items));
    setCursor(r.data.next_cursor ?? null);
    setState("ok");
  }, []);

  useEffect(() => {
    const ctl = new AbortController();
    void call<TagItem[]>("GET", `/api/communities/${id}/tags`, undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setTags(r.data); });
    return () => ctl.abort();
  }, [id]);

  useEffect(() => {
    const ctl = new AbortController();
    const q = tag ? `?tag=${encodeURIComponent(tag)}` : "";
    void call<QuestionPage>("GET", `/api/communities/${id}/questions${q}`, undefined, { signal: ctl.signal }).then((r) => {
      if (!ctl.signal.aborted) apply(null, r);
    });
    return () => ctl.abort();
  }, [id, tag, version, apply]);

  function loadMore(cur: string) {
    setMore(true);
    const t = tag ? `&tag=${encodeURIComponent(tag)}` : "";
    void call<QuestionPage>("GET", `/api/communities/${id}/questions?cursor=${encodeURIComponent(cur)}${t}`)
      .then((r) => apply(cur, r))
      .finally(() => setMore(false));
  }
  const reload = () => { setState("loading"); setVersion((v) => v + 1); };
  // Thẻ nằm trên URL để liên kết "Thẻ nổi bật" và nút Quay lại hoạt động đúng.
  const pick = (t: string) => { setState("loading"); void nav(`/c/${id}${t ? `?tag=${encodeURIComponent(t)}` : ""}`, { replace: index }); };
  const H = index ? "h1" : "h2";

  if (state === "notfound") return <p role="alert">Không tìm thấy cộng đồng này.</p>;
  return (
    <section aria-labelledby="list-title">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <H id="list-title" className={h1Cls}>Hỏi &amp; Đáp</H>
        <Button asChild variant="secondary" className="px-4"><Link to={`/c/${id}/ask`}><Icon name="plus" className="h-4 w-4" />Đặt câu hỏi</Link></Button>
      </div>
      {tags.length > 0 && (
        <div className="mt-4">
          <label htmlFor="tag-filter" className="sr-only">Lọc theo thẻ</label>
          <select id="tag-filter" value={tag} onChange={(e) => pick(e.target.value)} className={`${fieldCls} min-h-11 w-full px-3 text-sm font-medium`}>
            <option value="">Tất cả thẻ</option>
            {tags.map((t) => (<option key={t.id} value={t.slug}>{t.name}</option>))}
          </select>
        </div>
      )}
      {state === "loading" && <ListSkeleton label="Đang tải câu hỏi…" />}
      {state === "error" && <ErrorRetry message="Không thể tải danh sách câu hỏi." onRetry={reload} />}
      {state === "ok" && (items.length === 0 ? (
        <Empty>
          <p>{tag ? "Không có câu hỏi nào với thẻ này." : "Chưa có câu hỏi nào."}</p>
          {!tag && <p className="mt-2"><Link className="text-primary underline" to={`/c/${id}/ask`}>Hãy là người đầu tiên đặt câu hỏi.</Link></p>}
        </Empty>
      ) : (
        <ul className={`${cardCls} mt-4 divide-y divide-border overflow-hidden`} aria-label="Danh sách câu hỏi">
          {items.map((q) => <Row key={q.id} active={pathname === `/q/${q.id}`} r={{
            to: `/q/${q.id}`, title: q.title, author_id: q.author_id, author_name: q.author_name, accepted: q.has_accepted_answer,
            meta: [relativeTime(q.created_at), `${q.answer_count} trả lời`, q.status === "closed" ? "Đã đóng" : "", q.status === "pending" ? "Đang chờ duyệt" : ""],
          }} />)}
        </ul>
      ))}
      {state === "ok" && cursor && (
        <Button className="mt-4 w-full" variant="secondary" disabled={more} onClick={() => loadMore(cursor)}>
          {more ? "Đang tải…" : "Xem thêm"}
        </Button>
      )}
    </section>
  );
}

export function AskPage() {
  const { id = "" } = useParams();
  return <Composer key={id} communities={[{ id, name: "" }]} kind="q" draftKey={id} page={{ title: "Đặt câu hỏi", back: `/c/${id}` }} />;
}
