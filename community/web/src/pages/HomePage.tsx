import { useEffect, useState } from "react";
import heroSmall from "@/assets/hero/community-office-900.webp";
import hero from "@/assets/hero/community-office.webp";
import { Link } from "react-router-dom";
import { Composer } from "@/components/Composer";
import { GroupCard } from "@/components/GroupCard";
import { Highlights, useHighlights } from "@/components/Highlights";
import { Icon } from "@/components/Icon";
import { Initials } from "@/components/Initials";
import { barCls, CopyLink, Reaction } from "@/components/PostActions";
import { useCommunities } from "@/components/Shell";
import { Empty, ErrorRetry, ListSkeleton } from "@/components/States";
import { Button } from "@/components/ui/button";
import { cardCls, h2Cls, KindBadge, moreCls, Segmented, Tags } from "@/components/ui/kit";
import { call, type FeedItem, type FeedPage, type Highlights as HighlightsData, type MeResult, type MyCommunity } from "@/lib/api";
import { relativeTime } from "@/lib/time";

const FILTERS = [["", "Tất cả"], ["question", "Câu hỏi"], ["topic", "Thảo luận"]] as const;

/** Thẻ bài viết trên bảng tin: thích và sao chép liên kết ngay tại chỗ, kèm trả lời mới nhất. Mọi chuỗi là văn bản thuần. */
function PostCard({ d, onReact }: { d: FeedItem; onReact: (n: number, on: boolean) => void }) {
  const q = d.kind === "question";
  const to = q ? `/q/${d.id}` : `/t/${d.id}`;
  const target = q ? d.id : d.first_post_id;
  const r = d.last_reply;
  return (
    <li className="py-5">
      <div className="flex items-start gap-3 sm:gap-4">
        <Initials id={d.author_id} name={d.author_name} className="sm:!h-14 sm:!w-14 sm:!text-base" />
        <div className="min-w-0 flex-1">
          <Link to={to} className="block break-words text-[1.0625rem] font-bold leading-snug hover:text-primary">{d.title}</Link>
          <p className="mt-0.5 break-words text-sm text-muted"><Link to={q ? `/c/${d.community_id}` : `/c/${d.community_id}/forum`} className="font-medium text-primary hover:underline">{d.community_name}</Link> · {d.author_name} · {relativeTime(d.created_at)}</p>
          {d.excerpt && <p className="mt-2 line-clamp-2 break-words text-[0.9375rem]">{d.excerpt}</p>}
          <Tags tags={d.tags} />
          {(d.has_accepted_answer || d.closed) && <p className="mt-2 flex gap-3 text-sm font-medium">{d.has_accepted_answer && <span className="flex items-center gap-1 text-success"><Icon name="check" className="h-4 w-4" />Đã có đáp án</span>}{d.closed && <span className="text-muted">Đã đóng</span>}</p>}
        </div>
        <span className="max-sm:hidden"><KindBadge kind={d.kind} /></span>
      </div>
      <div className={`${barCls} mt-2 border-t-0 pt-0 sm:ml-[3.75rem]`}>
        {target && <Reaction target={q ? "questions" : "posts"} id={target} on={d.my_vote} n={d.score} text={q ? "Hữu ích" : "Thích"} label={`${q ? "Hữu ích" : "Thích"}: ${d.title}`} onDone={onReact} />}
        <Link to={to} className="flex min-h-11 items-center gap-2 rounded-xl px-3 text-sm font-medium hover:bg-soft"><Icon name="chat" />Trả lời<span className="min-w-7 rounded-full bg-soft px-2 text-center text-xs font-semibold leading-6">{d.reply_count}</span><span className="sr-only"> cho {d.title}</span></Link>
        <CopyLink path={to} />
      </div>
      {r && (
        <div className="mt-2 rounded-xl bg-soft px-4 py-3 sm:ml-[4.5rem]">
          <div className="flex gap-3">
            <Initials id={r.author_id} name={r.author_name} className="!h-8 !w-8 !text-xs" />
            <p className="line-clamp-2 min-w-0 flex-1 break-words text-sm text-muted"><span className="font-semibold text-text">{r.author_name}:</span> {r.excerpt}</p>
          </div>
          {d.reply_count > 1 && <p className="ml-11"><Link to={to} className="inline-flex min-h-9 items-center text-sm font-medium text-primary hover:underline">Xem tất cả {d.reply_count} trả lời<span className="sr-only"> của {d.title}</span></Link></p>}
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
    <section aria-labelledby="feed-title" className={`${cardCls} mt-4 px-5 pt-4 pb-2`}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 id="feed-title" className={h2Cls}>Hoạt động mới</h2>
        <Segmented label="Lọc bảng tin" options={FILTERS} value={kind} onChange={(k) => { setState("loading"); setKind(k); }} />
      </div>
      {state === "loading" && <ListSkeleton label="Đang tải bảng tin…" />}
      {state === "error" && <ErrorRetry message="Không thể tải bảng tin." onRetry={() => { setState("loading"); setVersion((v) => v + 1); }} />}
      {state === "ok" && (items.length === 0 ? <Empty>Chưa có hoạt động nào. Hãy mở đầu bằng một câu hỏi hoặc thảo luận.</Empty> : (
        <ul aria-label="Bảng tin" className="mt-1 divide-y divide-border">
          {items.map((i) => <PostCard key={i.id} d={i} onReact={(score, my_vote) => setItems((p) => p.map((x) => (x.id === i.id ? { ...x, score, my_vote } : x)))} />)}
        </ul>
      ))}
      {state === "ok" && cursor && <Button className="mb-3 w-full" variant="secondary" disabled={busy} onClick={() => void more(cursor)}>{busy ? "Đang tải…" : "Xem thêm"}</Button>}
    </section>
  );
}

/** Ảnh nằm trên, chữ nằm dưới ở mobile; từ lg thì mảng xanh cắt chéo đè lên mép trái của ảnh. Chữ là văn bản thật, không nằm trong ảnh. */
function Hero({ title, children, action }: { title: string; children: React.ReactNode; action?: React.ReactNode }) {
  return (
    <section aria-labelledby="home-title" className="relative overflow-hidden lg:h-[clamp(22rem,26vw,31rem)]">
      <img src={hero} srcSet={`${heroSmall} 900w, ${hero} 1671w`} sizes="(min-width: 64rem) 68vw, 100vw" width={1671} height={941} alt="" fetchPriority="high"
        className="h-60 w-full object-cover object-[50%_22%] sm:h-80 lg:absolute lg:inset-y-0 lg:right-0 lg:h-full lg:w-[68%]" />
      <div className="hero-panel relative px-5 py-7 lg:flex lg:h-full lg:w-[43%] lg:flex-col lg:justify-center lg:pt-20 lg:pb-0 lg:pr-[10%] lg:pl-8">
        <h1 id="home-title" className="text-[1.75rem] font-bold leading-tight tracking-tight lg:text-[clamp(1.875rem,2.9vw,3rem)]">{title}</h1>
        <div className="mt-2 max-w-[24rem] text-base lg:text-lg">{children}</div>
        {action && <div className="mt-5">{action}</div>}
      </div>
    </section>
  );
}
const heroBtn = "inline-flex min-h-12 items-center gap-4 rounded-xl bg-white px-6 font-bold text-[#0038e5] hover:bg-[#dfe9ff]";

/** Dải hồ sơ. Chưa có cấp độ và điểm XP: LMS chưa cung cấp hai số này cho Community nên không hiện số giả. */
function Profile({ id, name, items, h }: { id: string; name: string; items: MyCommunity[]; h: HighlightsData | null }) {
  const n = (x: number) => x.toLocaleString("vi-VN");
  return (
    <section aria-label="Hồ sơ của tôi" className={`${cardCls} flex flex-wrap items-center gap-x-8 gap-y-4 px-5 py-3.5`}>
      <div className="flex min-w-0 items-center gap-4">
        <Initials id={id} name={name} className="!h-16 !w-16 !rounded-xl !text-xl" />
        <div className="min-w-0"><p className="break-words text-lg font-bold leading-snug">{name}</p><Link to="/me/avatar" className={moreCls}>Đổi ảnh đại diện</Link></div>
      </div>
      {h && (
        <dl aria-label="Trong các cộng đồng của tôi" className="flex gap-6">
          {([["Câu hỏi", h.stats.questions], ["Thảo luận", h.stats.topics], ["Trả lời", h.stats.replies]] as const).map(([k, v]) => <div key={k} className="flex flex-col-reverse"><dt className="text-xs text-muted">{k}</dt><dd className="text-xl font-bold leading-tight">{n(v)}</dd></div>)}
        </dl>
      )}
      <div className="flex min-w-0 flex-1 basis-80 flex-wrap items-center gap-2 xl:flex-nowrap xl:border-l xl:border-border xl:pl-8">
        <p className="mr-2 shrink-0 font-bold">Đã tham gia ({items.length})</p>
        {items.slice(0, 3).map((c) => <Link key={c.id} to={`/c/${c.id}`} title={c.name} className="flex min-h-10 min-w-0 max-w-56 items-center rounded-xl bg-tint px-3.5 text-sm font-medium hover:underline pointer-coarse:min-h-11"><span className="truncate">{c.name}</span></Link>)}
        <Link to="/groups" className={`${moreCls} ml-auto shrink-0`}>Xem tất cả<Icon name="arrow" className="h-4 w-4" /></Link>
      </div>
    </section>
  );
}

export function HomePage({ me }: { me: MeResult | null }) {
  if (me?.state === "authenticated") return <Overview id={me.me.id} name={me.me.display_name} />;
  return (
    <Hero title="Kết nối qua tri thức" action={me?.state === "anonymous" && <a href="/auth/login" className={heroBtn}>Đăng nhập<Icon name="arrow" /></a>}>
      {me === null && <p role="status">Đang tải…</p>}
      {me?.state === "error" && <p role="alert">Không thể kết nối máy chủ. Vui lòng thử lại sau.</p>}
      {me?.state === "anonymous" && <p>Đăng nhập bằng tài khoản LMS để xem câu hỏi và thảo luận.</p>}
    </Hero>
  );
}

function Overview({ id, name }: { id: string; name: string }) {
  const res = useCommunities();
  const h = useHighlights();
  const items = res?.state === "ok" ? res.items : [];
  return (
    <>
      <Hero title="Kết nối qua tri thức" action={<Link to="/groups" className={heroBtn}>Khám phá cộng đồng<Icon name="arrow" /></Link>}>
        <p>Trao đổi chuyên môn, giải quyết vấn đề và cùng nhau phát triển.</p>
      </Hero>
      <div className="mx-auto grid max-w-[1536px] gap-6 px-3 py-5 sm:px-4 lg:px-8">
        {res === null && <ListSkeleton rows={3} label="Đang tải cộng đồng…" />}
        {res?.state === "error" && <ErrorRetry message="Không thể tải danh sách cộng đồng." onRetry={() => window.location.reload()} />}
        {res?.state === "ok" && items.length === 0 && <Empty>Bạn chưa tham gia cộng đồng nào. Ghi danh một khóa học trên LMS để bắt đầu.</Empty>}
        {items.length > 0 && (
          <>
            <Profile id={id} name={name} items={items} h={h} />
            <section aria-labelledby="my-communities">
              <div className="flex items-center justify-between gap-3"><h2 id="my-communities" className="text-2xl font-bold tracking-tight">Cộng đồng của tôi</h2><Link to="/groups" className={moreCls}>Xem tất cả<span className="sr-only"> cộng đồng</span><Icon name="arrow" className="h-4 w-4" /></Link></div>
              <ul className="mt-3 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">{items.slice(0, 3).map((c) => <GroupCard key={c.id} c={c} />)}</ul>
            </section>
            <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1.3fr)_minmax(0,1fr)]">
              <div className="min-w-0"><Composer communities={items.filter((c) => c.access === "full")} kind="q" draftKey="home" /><Feed /></div>
              {h && <aside aria-label="Nổi bật" className="grid min-w-0 gap-4"><Highlights h={h} /></aside>}
            </div>
          </>
        )}
      </div>
    </>
  );
}
