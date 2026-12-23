import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Composer } from "@/components/Composer";
import { Highlights } from "@/components/Highlights";
import { Icon } from "@/components/Icon";
import { Initials } from "@/components/Initials";
import { barCls, CopyLink, Reaction } from "@/components/PostActions";
import { useCommunities } from "@/components/Shell";
import { Empty, ErrorRetry, ListSkeleton } from "@/components/States";
import { Button } from "@/components/ui/button";
import { Byline, cardCls, h1Cls, h2Cls, KindBadge, Segmented, Tags } from "@/components/ui/kit";
import { call, type FeedItem, type FeedPage, type MeResult, type MyCommunity } from "@/lib/api";
import { describe } from "@/lib/labels";
import { relativeTime } from "@/lib/time";

const FILTERS = [["", "Tất cả"], ["question", "Câu hỏi"], ["topic", "Thảo luận"]] as const;

/** Thẻ bài viết trên bảng tin: thích và sao chép liên kết ngay tại chỗ, kèm trả lời mới nhất. Mọi chuỗi là văn bản thuần. */
function PostCard({ d, onReact }: { d: FeedItem; onReact: (n: number, on: boolean) => void }) {
  const q = d.kind === "question";
  const to = q ? `/q/${d.id}` : `/t/${d.id}`;
  const target = q ? d.id : d.first_post_id;
  const r = d.last_reply;
  return (
    <li className={`${cardCls} px-5 pt-5 pb-2`}>
      <Byline id={d.author_id} name={d.author_name} right={<KindBadge kind={d.kind} />}>
        <Icon name="clock" className="mr-1 inline h-3.5 w-3.5" />{relativeTime(d.created_at)} trong <Link to={q ? `/c/${d.community_id}` : `/c/${d.community_id}/forum`} className="font-semibold text-text hover:underline">{d.community_name}</Link>
      </Byline>
      <Link to={to} className="mt-3 block break-words font-serif text-lg font-semibold leading-snug hover:text-primary">{d.title}</Link>
      {d.excerpt && <p className="mt-1 line-clamp-3 break-words text-[0.9375rem] text-muted">{d.excerpt}</p>}
      <Tags tags={d.tags} />
      {(d.has_accepted_answer || d.closed) && <p className="mt-3 flex gap-3 text-xs font-medium">{d.has_accepted_answer && <span className="flex items-center gap-1 text-success"><Icon name="check" className="h-4 w-4" />Đã có đáp án</span>}{d.closed && <span className="text-muted">Đã đóng</span>}</p>}
      <div className={`${barCls} mt-4`}>
        {target && <Reaction target={q ? "questions" : "posts"} id={target} on={d.my_vote} n={d.score} text={q ? "Hữu ích" : "Thích"} label={`${q ? "Hữu ích" : "Thích"}: ${d.title}`} onDone={onReact} />}
        <Link to={to} className="flex min-h-11 items-center gap-2 rounded-xl px-3 text-sm font-medium hover:bg-soft"><Icon name="chat" />Trả lời<span className="min-w-7 rounded-full bg-soft px-2 text-center text-xs font-semibold leading-6">{d.reply_count}</span><span className="sr-only"> cho {d.title}</span></Link>
        <CopyLink path={to} />
      </div>
      {r && (
        <div className="mt-2 border-t border-border pt-3 pb-2">
          <div className="flex gap-3">
            <Initials id={r.author_id} name={r.author_name} className="!h-8 !w-8 !text-xs" />
            <p className="line-clamp-2 min-w-0 flex-1 break-words text-sm text-muted"><span className="font-semibold text-text">{r.author_name}:</span> {r.excerpt}</p>
          </div>
          {d.reply_count > 1 && <p className="text-center"><Link to={to} className="inline-flex min-h-9 items-center text-sm font-medium text-primary hover:underline">Xem tất cả {d.reply_count} trả lời<span className="sr-only"> của {d.title}</span></Link></p>}
        </div>
      )}
    </li>
  );
}

function Feed() {
  const [kind, setKind] = useState<(typeof FILTERS)[number][0]>("");
  const [items, setItems] = useState<FeedItem[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [state, setState] = useState<"loading" | "ok" | "error">("loading");
  const [busy, setBusy] = useState(false);
  const [version, setVersion] = useState(0);
  useEffect(() => {
    const ctl = new AbortController();
    void call<FeedPage>("GET", `/api/feed${kind ? `?kind=${kind}` : ""}`, undefined, { signal: ctl.signal }).then((r) => {
      if (ctl.signal.aborted) return;
      if (!r.ok) { setState("error"); return; }
      setItems(r.data.items); setCursor(r.data.next_cursor ?? null); setState("ok");
    });
    return () => ctl.abort();
  }, [kind, version]);
  async function more(cur: string) {
    setBusy(true);
    const r = await call<FeedPage>("GET", `/api/feed?${new URLSearchParams({ ...(kind && { kind }), cursor: cur }).toString()}`);
    // Bài vừa có hoạt động mới có thể nhảy trang: bỏ dòng đã hiện để không lặp.
    if (r.ok) { setItems((p) => [...p, ...r.data.items.filter((x) => !p.some((y) => y.id === x.id))]); setCursor(r.data.next_cursor ?? null); }
    setBusy(false);
  }
  return (
    <section aria-labelledby="feed-title" className="mt-7">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 id="feed-title" className={h2Cls}>Hoạt động mới</h2>
        <Segmented label="Lọc bảng tin" options={FILTERS} value={kind} onChange={(k) => { setState("loading"); setKind(k); }} />
      </div>
      {state === "loading" && <ListSkeleton label="Đang tải bảng tin…" />}
      {state === "error" && <ErrorRetry message="Không thể tải bảng tin." onRetry={() => { setState("loading"); setVersion((v) => v + 1); }} />}
      {state === "ok" && (items.length === 0 ? <Empty>Chưa có hoạt động nào. Hãy mở đầu bằng một câu hỏi hoặc thảo luận.</Empty> : (
        <ul aria-label="Bảng tin" className="mt-4 grid gap-4">
          {items.map((i) => <PostCard key={i.id} d={i} onReact={(score, my_vote) => setItems((p) => p.map((x) => (x.id === i.id ? { ...x, score, my_vote } : x)))} />)}
        </ul>
      ))}
      {state === "ok" && cursor && <Button className="mt-4 w-full" variant="secondary" disabled={busy} onClick={() => void more(cursor)}>{busy ? "Đang tải…" : "Xem thêm"}</Button>}
    </section>
  );
}

/** Hiện 6 cộng đồng đầu; đủ danh sách ở thanh bên. */
function MyCommunities({ items }: { items: MyCommunity[] }) {
  return (
    <section aria-labelledby="my-communities">
      <h2 id="my-communities" className={h2Cls}>Cộng đồng của tôi</h2>
      <ul className={`${cardCls} mt-3 divide-y divide-border overflow-hidden`}>
        {items.slice(0, 6).map((c) => (
          <li key={c.id} className="relative flex items-center gap-3 px-4 py-3 text-sm hover:bg-soft">
            <Initials id={c.id} name={c.name} square />
            <div className="min-w-0"><Link to={`/c/${c.id}`} className="line-clamp-2 break-words font-medium leading-snug after:absolute after:inset-0">{c.name}</Link><p className="text-xs text-muted">{describe(c)}</p></div>
          </li>
        ))}
      </ul>
      {items.length > 6 && <p className="mt-2 text-xs text-muted">Và {items.length - 6} cộng đồng khác trong menu.</p>}
    </section>
  );
}

export function HomePage({ me }: { me: MeResult | null }) {
  const res = useCommunities();
  if (me?.state !== "authenticated") return (
    <section aria-labelledby="home-title" className="max-w-2xl py-16 lg:py-32">
      <h1 id="home-title" className="font-serif text-4xl font-semibold leading-tight lg:text-6xl">Cộng đồng học tập</h1>
      {me === null && <p role="status" className="mt-4 text-lg">Đang tải…</p>}
      {me?.state === "error" && <p role="alert" className="mt-4 text-lg">Không thể kết nối máy chủ. Vui lòng thử lại sau.</p>}
      {me?.state === "anonymous" && <p className="mt-4 text-lg">Đăng nhập bằng tài khoản LMS để xem câu hỏi và thảo luận.</p>}
    </section>
  );
  const items = res?.state === "ok" ? res.items : [];
  return (
    <div className="mx-auto grid max-w-[1120px] gap-8 px-4 py-7 lg:px-8 lg:py-8 xl:grid-cols-[minmax(0,1fr)_19rem]">
      <div className="min-w-0">
        <h1 className={h1Cls}>Xin chào, {me.me.display_name}</h1>
        {res === null && <ListSkeleton rows={3} label="Đang tải cộng đồng…" />}
        {res?.state === "error" && <ErrorRetry message="Không thể tải danh sách cộng đồng." onRetry={() => window.location.reload()} />}
        {res?.state === "ok" && (items.length === 0 ? <Empty>Bạn chưa tham gia cộng đồng nào. Ghi danh một khóa học trên LMS để bắt đầu.</Empty> : (
          <><div className="mt-5"><Composer communities={items.filter((c) => c.access === "full")} kind="q" draftKey="home" /></div><Feed /></>
        ))}
      </div>
      {items.length > 0 && <aside aria-label="Tổng quan" className="grid min-w-0 content-start gap-7"><MyCommunities items={items} /><Highlights /></aside>}
    </div>
  );
}
