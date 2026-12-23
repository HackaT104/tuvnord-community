import { useEffect, useRef, useState } from "react";
import { Link, useLocation, useParams } from "react-router-dom";
import { Composer } from "@/components/Composer";
import { Editor } from "@/components/Editor";
import { Icon } from "@/components/Icon";
import { barCls, CopyLink, Reaction } from "@/components/PostActions";
import { useOpened } from "@/components/Shell";
import { Empty, ListSkeleton } from "@/components/States";
import { relativeTime } from "@/lib/time";
import { Button } from "@/components/ui/button";
import { Byline, cardCls, fieldCls, h1Cls, Row } from "@/components/ui/kit";
import {
  call, newKey,
  type ApiResult, type CategoryView, type PostPageData, type PostView,
  type TopicPageData, type TopicState, type TopicSummary, type TopicView,
} from "@/lib/api";
import { WatchControl } from "./WatchControl";
import { ReportButton } from "./ReportButton";

/** Khung danh sách bên trái của Diễn đàn. `index` ⇒ đây là trang chính nên tiêu đề là h1. */
export function TopicList({ id, index }: { id: string; index: boolean }) {
  const { pathname } = useLocation();
  const [cats, setCats] = useState<CategoryView[]>([]);
  const [cat, setCat] = useState("");
  const [items, setItems] = useState<TopicSummary[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [state, setState] = useState<"loading" | "ok" | "error" | "notfound">("loading");

  const apply = (append: boolean, r: ApiResult<TopicPageData>) => {
    if (!r.ok) { setState(r.status === 404 ? "notfound" : "error"); return; }
    setItems((p) => (append ? [...p, ...r.data.items] : r.data.items));
    setCursor(r.data.next_cursor ?? null);
    setState("ok");
  };
  useEffect(() => {
    const ctl = new AbortController();
    void call<CategoryView[]>("GET", `/api/communities/${id}/categories`, undefined, { signal: ctl.signal }).then((r) => {
      if (!ctl.signal.aborted && r.ok) setCats(r.data);
    });
    return () => ctl.abort();
  }, [id]);
  useEffect(() => {
    const ctl = new AbortController();
    const q = cat ? `?category_id=${cat}` : "";
    void call<TopicPageData>("GET", `/api/communities/${id}/topics${q}`, undefined, { signal: ctl.signal }).then((r) => {
      if (!ctl.signal.aborted) apply(false, r);
    });
    return () => ctl.abort();
  }, [id, cat]);

  const H = index ? "h1" : "h2";
  if (state === "notfound") return <p role="alert">Không tìm thấy cộng đồng này.</p>;
  return (
    <section aria-labelledby="list-title">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <H id="list-title" className={h1Cls}>Diễn đàn</H>
        <Button asChild variant="secondary" className="px-4"><Link to={`/c/${id}/forum/new`}><Icon name="plus" className="h-4 w-4" />Chủ đề mới</Link></Button>
      </div>
      {cats.length > 0 && (
        <div className="mt-4">
          <label htmlFor="cat" className="sr-only">Chuyên mục</label>
          <select id="cat" value={cat} onChange={(e) => setCat(e.target.value)} className={`${fieldCls} min-h-11 w-full px-3 text-sm font-medium`}>
            <option value="">Tất cả chuyên mục</option>
            {cats.map((c) => (<option key={c.id} value={c.id}>{c.name}</option>))}
          </select>
        </div>
      )}
      {state === "loading" && <ListSkeleton label="Đang tải diễn đàn…" />}
      {state === "error" && <p role="alert" className="mt-6 text-danger">Không thể tải diễn đàn.</p>}
      {state === "ok" && (items.length === 0 ? <Empty>Chưa có chủ đề nào.</Empty> : (
        <ul className={`${cardCls} mt-4 divide-y divide-border overflow-hidden`} aria-label="Danh sách chủ đề">
          {items.map((t) => <Row key={t.id} active={pathname === `/t/${t.id}`} r={{
            to: `/t/${t.id}`, title: t.title, author_id: t.author_id, author_name: t.author_name, pinned: t.pinned,
            meta: [relativeTime(t.last_post_at), `${Math.max(0, t.post_count - 1)} trả lời`, t.status !== "open" ? "Đã đóng" : ""],
          }} />)}
        </ul>
      ))}
      {state === "ok" && cursor && (
        <Button className="mt-4 w-full" variant="secondary" onClick={() => {
          const q = `?cursor=${encodeURIComponent(cursor)}${cat ? `&category_id=${cat}` : ""}`;
          void call<TopicPageData>("GET", `/api/communities/${id}/topics${q}`).then((r) => apply(true, r));
        }}>Xem thêm</Button>
      )}
    </section>
  );
}

export function NewTopicPage() {
  const { id = "" } = useParams();
  return <Composer key={id} communities={[{ id, name: "" }]} kind="t" draftKey={id} page={{ title: "Chủ đề mới", back: `/c/${id}/forum` }} />;
}

export function TopicPage() {
  const { id = "" } = useParams();
  return <Topic key={id} id={id} />;
}

function Topic({ id }: { id: string }) {
  const [topic, setTopic] = useState<TopicView | null>(null);
  const [posts, setPosts] = useState<PostView[]>([]);
  const [next, setNext] = useState<number | null>(null);
  const [st, setSt] = useState<TopicState | null>(null);
  const [state, setState] = useState<"loading" | "ok" | "notfound" | "error">("loading");
  const [body, setBody] = useState("");
  const [replyTo, setReplyTo] = useState<number | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const key = useRef(newKey());
  const { report } = useOpened();

  useEffect(() => {
    const ctl = new AbortController();
    const o = { signal: ctl.signal };
    void Promise.all([
      call<TopicView>("GET", `/api/topics/${id}`, undefined, o),
      call<PostPageData>("GET", `/api/topics/${id}/posts`, undefined, o),
      call<TopicState>("GET", `/api/topics/${id}/my-state`, undefined, o),
    ]).then(([t, p, s]) => {
      if (ctl.signal.aborted) return;
      if (!t.ok) { setState(t.status === 404 ? "notfound" : "error"); return; }
      setTopic(t.data);
      report({ path: `/t/${id}`, community: t.data.community_id, kind: "t" });
      if (p.ok) { setPosts(p.data.items); setNext(p.data.next_after ?? null); }
      if (s.ok) setSt(s.data);
      setState("ok");
    });
    return () => ctl.abort();
  }, [id, report]);

  async function reply(e: React.FormEvent) {
    e.preventDefault();
    setErr(null);
    const r = await call<PostView>("POST", `/api/topics/${id}/posts`, { body_md: body, reply_to_post_number: replyTo ?? undefined }, { idempotencyKey: key.current });
    if (r.ok) { setPosts((p) => [...p, r.data]); setBody(""); setReplyTo(null); key.current = newKey(); }
    else setErr(r.status === 403 ? "Bạn không thể đăng vào chủ đề này (đã đóng hoặc tài khoản bị hạn chế)." : r.status === 429 ? "Bạn đăng quá nhanh, vui lòng thử lại sau." : r.message);
  }
  async function bookmark() {
    const on = !(st?.bookmarked ?? false);
    const r = await call<void>(on ? "PUT" : "DELETE", `/api/topics/${id}/bookmark`);
    if (r.ok) setSt((s) => (s ? { ...s, bookmarked: on } : s));
  }

  if (state === "loading") return <p role="status" className="mt-6 text-muted">Đang tải…</p>;
  if (state === "notfound") return <p role="alert" className="mt-6">Không tìm thấy chủ đề.</p>;
  if (state === "error" || !topic) return <p role="alert" className="mt-6 text-danger">Không thể tải chủ đề.</p>;
  const closed = topic.status !== "open";
  return (
    <article>
      <p className="mb-4 lg:hidden"><Link className="text-primary underline" to={`/c/${topic.community_id}/forum`}>← Diễn đàn</Link></p>
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1"><h1 className={h1Cls}>{topic.title}</h1><p className="mt-1 text-sm text-muted">{topic.author_name}{closed ? " · Chủ đề đã đóng" : ""}</p></div>
        <Button type="button" variant="secondary" className="shrink-0 px-3" aria-pressed={st?.bookmarked ?? false} onClick={() => void bookmark()}>
          <Icon name="bookmark" className={`h-5 w-5 ${st?.bookmarked ? "fill-primary/30 text-primary" : ""}`} /><span className="max-sm:sr-only">{st?.bookmarked ? "Bỏ đánh dấu" : "Đánh dấu"}</span>
        </Button>
      </div>
      <WatchControl kind="topic" id={id} />
      {posts.map((p) => (
        <section key={p.id} id={`post-${p.post_number}`} aria-label={`Bài ${p.post_number} của ${p.author_name}`} className={`${cardCls} mt-4 px-5 pt-5 pb-2`}>
          <Byline id={p.author_id} name={p.author_name}>
            #{p.post_number} · {relativeTime(p.created_at)}
            {p.reply_to_post_number ? <> · trả lời <a className="text-primary underline" href={`#post-${p.reply_to_post_number}`}>#{p.reply_to_post_number}</a></> : null}
          </Byline>
          {/* HTML đã được server sanitize (allow-list). */}
          <div className="prose-content mt-4" dangerouslySetInnerHTML={{ __html: p.body_html }} />
          <div className={`${barCls} mt-4`}>
            <Reaction target="posts" id={p.id} on={st?.liked_post_ids.includes(p.id) ?? false} n={p.like_count} text="Thích" label={`Thích bài ${p.post_number}`} onDone={(n, on) => {
              setPosts((all) => all.map((x) => (x.id === p.id ? { ...x, like_count: n } : x)));
              setSt((s) => (s ? { ...s, liked_post_ids: on ? [...s.liked_post_ids, p.id] : s.liked_post_ids.filter((i) => i !== p.id) } : s));
            }} />
            {!closed && <button type="button" className="flex min-h-11 items-center gap-2 rounded-xl px-3 text-sm font-medium hover:bg-soft" onClick={() => { setReplyTo(p.post_number); document.getElementById("p-body")?.focus(); }}><Icon name="chat" />Trả lời bài này</button>}
            <CopyLink path={`/t/${id}#post-${p.post_number}`} />
            {p.status === "visible" && <span className="ml-auto"><ReportButton kind="post" id={p.id} /></span>}
            {p.status === "pending" && <span className="text-sm text-muted">Đang chờ duyệt</span>}
          </div>
        </section>
      ))}
      {next !== null && (
        <Button className="mt-4 w-full" variant="secondary" onClick={() => {
          void call<PostPageData>("GET", `/api/topics/${id}/posts?after=${next}`).then((r) => {
            if (r.ok) { setPosts((p) => [...p, ...r.data.items]); setNext(r.data.next_after ?? null); }
          });
        }}>Xem thêm bài</Button>
      )}
      {!closed && (
        <form onSubmit={(e) => void reply(e)} className={`${cardCls} mt-6 p-4 lg:p-5`}>
          <Editor id="p-body" communityId={topic.community_id} rows={3} value={body} onChange={setBody} label={`Bài viết của bạn${replyTo ? ` (trả lời #${replyTo})` : ""}`}
            actions={(up) => <>{replyTo && <Button type="button" variant="secondary" onClick={() => setReplyTo(null)}>Bỏ trả lời #{replyTo}</Button>}<Button type="submit" disabled={up}>Đăng bài</Button></>} />
          {err && <p role="alert" className="mt-2 text-danger">{err}</p>}
        </form>
      )}
    </article>
  );
}
