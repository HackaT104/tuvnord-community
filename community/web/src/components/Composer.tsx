import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { Editor } from "@/components/Editor";
import { Icon } from "@/components/Icon";
import { Initials } from "@/components/Initials";
import { useMe } from "@/components/Shell";
import { Button } from "@/components/ui/button";
import { cardCls, fieldCls, h1Cls, Segmented } from "@/components/ui/kit";
import { call, newKey, type CategoryView, type QuestionView, type SimilarQuestion, type TagItem, type TopicView } from "@/lib/api";
import { useDraft } from "@/lib/draft";
import { discardFile, splitFiles } from "@/lib/files";

export type PostKind = "q" | "t";
const KINDS = [["q", "Câu hỏi"], ["t", "Thảo luận"]] as const;

/** Tải một danh sách theo cộng đồng; kết quả gắn với url nên đổi cộng đồng không bao giờ hiện dữ liệu cũ. */
function useList<T>(url: string | null): T[] {
  const [res, setRes] = useState<{ url: string; items: T[] } | null>(null);
  useEffect(() => {
    if (!url) return;
    const ctl = new AbortController();
    void call<T[]>("GET", url, undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setRes({ url, items: r.data }); });
    return () => ctl.abort();
  }, [url]);
  return res?.url === url ? res.items : [];
}

/**
 * Ô soạn bài kiểu mạng xã hội: thu gọn thành một dòng, bấm vào thì mở ngay tại chỗ.
 * Một `communities` duy nhất ⇒ không hỏi đăng ở đâu. `page` ⇒ luôn mở, có tiêu đề h1 (trang /ask và /forum/new).
 */
export function Composer({ communities, kind: first, draftKey, page }: { communities: { id: string; name: string }[]; kind: PostKind; draftKey: string; page?: { title: string; back: string } }) {
  const me = useMe();
  const nav = useNavigate();
  const [open, setOpen] = useState(page !== undefined);
  const [kind, setKind] = useState<PostKind>(first);
  const [picked, setPicked] = useState("");
  const community = communities.some((c) => c.id === picked) ? picked : communities[0]?.id ?? "";
  // Nháp dùng chung cho cả hai loại bài: đổi "Câu hỏi" ↔ "Thảo luận" không mất chữ đã gõ.
  const dt = useDraft(`draft:q:${draftKey}:title`);
  const db = useDraft(`draft:q:${draftKey}:body`);
  const [tags, setTags] = useState<string[]>([]);
  const [cat, setCat] = useState("");
  const [similar, setSimilar] = useState<{ title: string; items: SimilarQuestion[] } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Một khóa cho mỗi lần soạn: bấm gửi lại do lỗi mạng không tạo bài trùng.
  const key = useRef(newKey());
  const titleBox = useRef<HTMLInputElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const q = kind === "q";
  const allTags = useList<TagItem>(open && q && community ? `/api/communities/${community}/tags` : null);
  const cats = useList<CategoryView>(open && !q && community ? `/api/communities/${community}/categories` : null).filter((c) => c.can_post);
  const category = cats.some((c) => c.id === cat) ? cat : cats[0]?.id ?? "";
  const chosen = tags.filter((t) => allTags.some((a) => a.slug === t));
  const title = dt.value.trim();
  const max = q ? 150 : 200;

  // Gợi ý câu hỏi tương tự khi gõ tiêu đề (debounce 400 ms; gõ không dấu vẫn khớp, xử lý ở server).
  useEffect(() => {
    if (!open || !q || !community || title.length < 4) return;
    const ctl = new AbortController();
    const h = setTimeout(() => {
      void call<SimilarQuestion[]>("GET", `/api/communities/${community}/similar-questions?title=${encodeURIComponent(title)}`, undefined, { signal: ctl.signal }).then((r) => {
        if (!ctl.signal.aborted) setSimilar({ title, items: r.ok ? r.data : [] });
      });
    }, 400);
    return () => { clearTimeout(h); ctl.abort(); };
  }, [open, q, community, title]);

  const expand = (k: PostKind) => { setKind(k); setOpen(true); moved.current = true; };
  const collapse = () => { setOpen(false); moved.current = true; };
  // Chuyển tiêu điểm ngay khi vẽ xong (không đợi khung hình sau) để không giật con trỏ khỏi ô người dùng vừa bấm.
  const moved = useRef(false);
  useLayoutEffect(() => {
    if (!moved.current) return;
    moved.current = false;
    (open ? titleBox : opener).current?.focus();
  }, [open]);
  const user = me?.state === "authenticated" ? me.me : null;
  const avatar = user && <Initials id={user.id} name={user.display_name} />;

  // Tệp thuộc cộng đồng nơi nó được tải lên (quyền xem theo cộng đồng đó).
  function move(to: string) {
    setPicked(to);
    const { text, files } = splitFiles(db.value);
    if (files.length === 0) return;
    db.set(text);
    files.forEach((f) => discardFile(f.id));
    setErr("Đã bỏ tệp đính kèm vì bạn đổi cộng đồng. Hãy chọn lại tệp.");
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setErr(null);
    if (!q && !category) { setErr("Cộng đồng này chưa có chuyên mục nào bạn được đăng thảo luận."); return; }
    setBusy(true);
    const o = { idempotencyKey: key.current };
    const r = q
      ? await call<QuestionView>("POST", `/api/communities/${community}/questions`, { title: dt.value, body_md: db.value, tags: chosen }, o)
      : await call<TopicView>("POST", `/api/categories/${category}/topics`, { title: dt.value, body_md: db.value }, o);
    setBusy(false);
    if (r.ok) { dt.clear(); db.clear(); void nav(`/${kind}/${r.data.id}`); return; }
    // 422 = nội dung chưa hợp lệ, người dùng sẽ sửa ⇒ khóa mới. Lỗi mạng thì giữ khóa để không tạo trùng.
    if (r.status === 422) key.current = newKey();
    setErr(r.status === 403 ? (q ? "Bạn không có quyền đặt câu hỏi trong cộng đồng này." : "Bạn không có quyền mở chủ đề trong chuyên mục này.") : r.status === 429 ? "Bạn đăng quá nhanh, vui lòng thử lại sau." : r.message);
  }

  if (communities.length === 0) return null;
  if (!open) return (
    <section aria-label="Tạo bài viết" className={`${cardCls} p-4`}>
      <div className="flex items-center gap-3">
        {avatar}
        <button ref={opener} type="button" onClick={() => expand(kind)} className="min-h-11 min-w-0 flex-1 rounded-full bg-soft px-5 py-2 text-left text-muted hover:text-text">Bạn muốn hỏi hay chia sẻ điều gì?</button>
      </div>
      <div className="mt-3 flex flex-wrap items-center gap-1 text-sm">
        <button type="button" onClick={() => expand("q")} className="flex min-h-11 items-center gap-2 rounded-xl px-3 font-medium hover:bg-soft"><Icon name="help" className="h-5 w-5 text-primary" />Đặt câu hỏi</button>
        <button type="button" onClick={() => expand("t")} className="flex min-h-11 items-center gap-2 rounded-xl px-3 font-medium hover:bg-soft"><Icon name="forum" className="h-5 w-5 text-primary" />Mở thảo luận</button>
        {(dt.value || db.value) && <span className="ml-auto flex items-center gap-1.5 text-muted"><Icon name="pen" className="h-4 w-4" />Có bản nháp</span>}
      </div>
    </section>
  );
  const saved = db.savedAt ?? dt.savedAt;
  return (
    <form onSubmit={(e) => void submit(e)} aria-labelledby="post-form" className={`${cardCls} p-4 lg:p-5`}>
      <div className="flex flex-wrap items-center gap-3">
        {avatar}
        {page ? <h1 id="post-form" className={`${h1Cls} min-w-0 flex-1`}>{page.title}</h1> : (
          <><h2 id="post-form" className="min-w-0 flex-1 font-semibold">Tạo bài viết</h2><Segmented label="Loại bài" options={KINDS} value={kind} onChange={setKind} /></>
        )}
      </div>
      {communities.length > 1 && (
        <><label htmlFor="post-in" className="mt-4 mb-1.5 block text-sm font-medium">Đăng trong cộng đồng</label>
          <select id="post-in" value={community} onChange={(e) => move(e.target.value)} className={`${fieldCls} min-h-11 w-full px-3`}>{communities.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}</select></>
      )}
      {!q && (
        <><label htmlFor="post-cat" className="mt-4 mb-1.5 block text-sm font-medium">Chuyên mục</label>
          <select id="post-cat" value={category} onChange={(e) => setCat(e.target.value)} className={`${fieldCls} min-h-11 w-full px-3`}>{cats.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}</select></>
      )}
      <label htmlFor="post-title" className="mt-4 mb-1.5 block text-sm font-medium">Tiêu đề <span className="font-normal text-muted">(6–{max} ký tự)</span></label>
      <input ref={titleBox} id="post-title" required minLength={6} maxLength={max} value={dt.value} onChange={(e) => dt.set(e.target.value)} aria-describedby="post-count" placeholder={q ? "Bạn đang vướng ở đâu?" : "Bạn muốn trao đổi về điều gì?"}
        className="min-h-11 w-full rounded-xl border border-border-strong bg-surface px-4 py-2" />
      <p id="post-count" className="mt-1 px-1 text-xs text-muted">{dt.value.length}/{max}</p>
      {q && similar?.title === title && similar.items.length > 0 && (
        <aside aria-label="Câu hỏi tương tự" className="mt-2 rounded-2xl bg-tint p-4 text-sm">
          <p className="font-medium">Có thể đã có người hỏi:</p>
          <ul className="mt-1 list-disc pl-5">{similar.items.map((x) => <li key={x.id}><Link className="text-primary underline" to={`/q/${x.id}`}>{x.title}</Link> · {x.answer_count} trả lời</li>)}</ul>
        </aside>
      )}
      {q && allTags.length > 0 && (
        <fieldset className="mt-3">
          <legend className="sr-only">Thẻ (tối đa 5)</legend>
          <p aria-hidden="true" className="mb-2 text-xs text-muted">Thẻ (tối đa 5)</p>
          <div className="flex flex-wrap gap-2">
            {allTags.map((t) => {
              const on = chosen.includes(t.slug);
              return (
                <label key={t.id} className={`flex min-h-9 cursor-pointer items-center gap-2 rounded-full px-3 text-sm pointer-coarse:min-h-11 ${on ? "bg-tint font-medium text-primary" : "bg-soft"}`}>
                  <input type="checkbox" checked={on} disabled={!on && chosen.length >= 5} onChange={(e) => setTags(e.target.checked ? [...chosen, t.slug] : chosen.filter((x) => x !== t.slug))} />{t.name}
                </label>
              );
            })}
          </div>
        </fieldset>
      )}
      <div className="mt-3">
        <Editor key={community} id="post-body" communityId={community} label="Nội dung" rows={page ? 7 : 4} value={db.value} onChange={db.set}
          actions={(up) => <>
            <span role="status" className="flex items-center gap-1.5 text-xs text-muted">{saved && <><Icon name="pen" className="h-4 w-4" />Đã lưu nháp lúc {saved.toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" })}</>}</span>
            {page ? <Button asChild variant="secondary"><Link to={page.back}>Hủy</Link></Button> : <Button type="button" variant="secondary" onClick={collapse}>Thu gọn</Button>}
            <Button type="submit" disabled={busy || up}>{busy ? "Đang gửi…" : q ? "Đăng câu hỏi" : "Đăng chủ đề"}</Button>
          </>} />
      </div>
      {err && <p role="alert" className="mt-3 text-danger">{err}</p>}
    </form>
  );
}
