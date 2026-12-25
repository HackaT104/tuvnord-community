import { createContext, useContext, useEffect, useMemo, useRef, useState } from "react";
import { Link, NavLink, useLocation, useMatch, useNavigate } from "react-router-dom";
import logoBlue from "@/assets/brand/tuv-nord-electric-blue.webp";
import { Icon } from "@/components/Icon";
import { Cover, Initials } from "@/components/Initials";
import { SiteFooter } from "@/components/SiteFooter";
import { Button } from "@/components/ui/button";
import { call, fetchCommunities, type CommunitiesResult, type MeResult } from "@/lib/api";
import { useManages } from "@/pages/CategoriesPage";
import { ModLink } from "@/pages/ModerationPage";

const CommunitiesCtx = createContext<CommunitiesResult | null>(null);
export const useCommunities = () => useContext(CommunitiesCtx);
const MeCtx = createContext<MeResult | null>(null);
export const useMe = () => useContext(MeCtx);

/** Trang câu hỏi / chủ đề chỉ có id bài: tải xong thì báo cộng đồng để thanh bên và danh sách bên trái biết đang ở đâu. */
export interface Opened { path: string; community: string; kind: "q" | "t" }
const OpenedCtx = createContext<{ opened: Opened | null; report: (o: Opened) => void }>({ opened: null, report: () => undefined });
export const useOpened = () => useContext(OpenedCtx);

/** Số chưa đọc, hỏi lại mỗi phút. */
function useUnread(url: string, enabled = true): number {
  const [n, setN] = useState(0);
  useEffect(() => {
    if (!enabled) return;
    const ctl = new AbortController();
    const load = () => void call<{ unread_count: number }>("GET", url, undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setN(r.data.unread_count); });
    load();
    const t = setInterval(load, 60_000);
    return () => { ctl.abort(); clearInterval(t); };
  }, [url, enabled]);
  return enabled ? n : 0;
}
const Count = ({ n, className = "" }: { n: number; className?: string }) => <span className={`min-w-5 rounded-full bg-primary px-1 text-center text-xs font-bold leading-5 text-on-primary ${className}`}>{n > 99 ? "99+" : n}</span>;
const iconBtn = "relative flex h-11 w-11 shrink-0 items-center justify-center rounded-xl hover:bg-soft";

function Bell() {
  const n = useUnread("/api/notifications/unread-count");
  return (
    <Link to="/notifications" aria-label={n > 0 ? `Thông báo, ${n} chưa đọc` : "Thông báo"} title="Thông báo" className={iconBtn}>
      <Icon name="bell" className="h-6 w-6" />
      {n > 0 && <Count n={n} className="absolute right-0 top-0" />}
    </Link>
  );
}

function Logo() {
  return (
    <Link to="/" aria-label="TUV NORD Learning Community" className="flex min-h-11 shrink-0 items-center gap-2.5 sm:gap-3">
      <img src={logoBlue} alt="TUV NORD" width={480} height={73} className="h-auto w-24 sm:w-[150px]" />
      <span className="text-sm font-medium leading-4 text-muted max-[359px]:hidden sm:leading-5">Learning <br className="sm:hidden" />Community</span>
    </Link>
  );
}

function GlobalSearch({ inputRef }: { inputRef: React.RefObject<HTMLInputElement | null> }) {
  const nav = useNavigate();
  const m = useMatch("/c/:id/*");
  return (
    <form role="search" aria-label="Tìm nhanh" className="relative hidden w-[190px] lg:block" onSubmit={(e) => {
      e.preventDefault();
      const q = new FormData(e.currentTarget).get("q");
      if (typeof q === "string" && q.trim()) void nav(`/search?q=${encodeURIComponent(q.trim())}${m?.params.id ? `&c=${m.params.id}` : ""}`);
    }}>
      <label htmlFor="g-search" className="sr-only">Tìm kiếm (phím tắt: /)</label>
      <input id="g-search" ref={inputRef} name="q" maxLength={200} placeholder="Tìm kiếm" className="block h-[34px] w-full rounded-full border border-border bg-white/60 pl-9 pr-9 text-[13px] placeholder:text-muted hover:bg-white focus:bg-white pointer-coarse:h-11 pointer-coarse:pr-3" />
      <Icon name="search" className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted" />
      <kbd aria-hidden="true" className="pointer-events-none absolute right-1.5 top-1/2 -translate-y-1/2 rounded-full bg-soft px-2 font-sans text-xs leading-[22px] text-muted pointer-coarse:hidden">/</kbd>
    </form>
  );
}

async function logout() {
  await call("POST", "/api/logout");
  try { sessionStorage.clear(); } catch { /* bỏ qua */ } // tin chat chưa gửi
  window.location.assign("/");
}

const ROLES: Record<string, string> = { super_admin: "Quản trị cấp cao", lms_admin: "Quản trị LMS", org_manager: "Quản lý tổ chức", instructor: "Giảng viên", learner: "Học viên" };

/** Ảnh và tên ở góc phải; bấm để mở menu (disclosure: Tab đi qua bình thường, Esc hoặc bấm ra ngoài để đóng). */
function Account({ id, name, role }: { id: string; name: string; role: string }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const btn = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") { setOpen(false); btn.current?.focus(); } };
    const out = (e: Event) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    document.addEventListener("keydown", key);
    document.addEventListener("pointerdown", out);
    document.addEventListener("focusin", out);
    return () => { document.removeEventListener("keydown", key); document.removeEventListener("pointerdown", out); document.removeEventListener("focusin", out); };
  }, [open]);
  const manages = useManages();
  const row = "flex min-h-11 w-full items-center gap-3 rounded-lg px-3 text-left text-sm hover:bg-soft";
  return (
    <div ref={box} role="region" aria-label="Tài khoản" className="relative">
      <button ref={btn} type="button" aria-expanded={open} aria-controls={open ? "account-menu" : undefined} onClick={() => setOpen((o) => !o)} className="flex min-h-11 min-w-11 items-center justify-center gap-2 rounded-full px-1 hover:bg-white/70">
        <Initials id={id} name={name} className="!h-8 !w-8 !text-xs" /><span className="sr-only">Tài khoản của {name}</span>
        <span aria-hidden="true" className="hidden max-w-28 text-left xl:block min-[1440px]:max-w-40"><span className="block truncate text-sm font-medium leading-5">{name}</span>{ROLES[role] && <span className="block truncate text-[11px] leading-[14px] text-muted">{ROLES[role]}</span>}</span><Icon name="down" className="h-4 w-4 max-sm:hidden" />
      </button>
      {open && (
        <div id="account-menu" className="absolute right-0 top-full z-40 mt-2 w-64 rounded-2xl border border-border bg-surface p-2 shadow-lg">
          <p className="break-words px-3 pt-1 pb-2 text-sm font-bold">{name}</p>
          <Link to="/me/avatar" onClick={() => setOpen(false)} className={row}><Icon name="pen" />Đổi ảnh đại diện</Link>
          {manages && <Link to="/categories" onClick={() => setOpen(false)} className={row}><Icon name="forum" />Quản lý chuyên mục</Link>}
          <button type="button" onClick={() => void logout()} className={row}><Icon name="logout" />Đăng xuất</button>
        </div>
      )}
    </div>
  );
}

/** Đang ở cộng đồng nào, khu vực nào. Trang /q/:id và /t/:id chỉ biết sau khi bài tải xong. */
function useWhere() {
  const { pathname } = useLocation();
  const { opened } = useOpened();
  const inUrl = useMatch("/c/:id/*")?.params.id;
  const here = opened?.path === pathname ? opened : null;
  return { cur: inUrl ?? here?.community, kind: here?.kind, inChat: useMatch("/c/:id/chat/*") !== null };
}

/** Các khu vực của một cộng đồng: thanh phụ ở desktop, mục con trong menu ở mobile. */
function Areas({ id, className }: { id: string; className: (s: { isActive: boolean }) => string }) {
  const { kind } = useWhere();
  return (
    <>
      <NavLink to={`/c/${id}`} end className={(x) => className({ isActive: x.isActive || kind === "q" })}><Icon name="help" />Hỏi &amp; Đáp</NavLink>
      <NavLink to={`/c/${id}/forum`} className={(x) => className({ isActive: x.isActive || kind === "t" })}><Icon name="forum" />Diễn đàn</NavLink>
      <NavLink to={`/c/${id}/chat`} className={className}><Icon name="chat" />Trò chuyện</NavLink>
      <ModLink communityId={id} className={className}><Icon name="shield" />Kiểm duyệt</ModLink>
    </>
  );
}

/** "Learning Portal" mở thẻ mới: cùng thẻ thì LMS cuộn về vị trí cũ (ScrollRestoration nhớ trong sessionStorage của thẻ); noopener để thẻ mới không chép sessionStorage đó. */
function MainNav({ unread }: { unread: number }) {
  const { pathname } = useLocation();
  const { inChat } = useWhere();
  const msg = inChat || pathname === "/messages";
  const items = [
    ["/", "Tổng quan", pathname === "/"],
    ["/groups", "Cộng đồng", !msg && /^\/(groups|c|q|t)(\/|$)/.test(pathname)],
    ["/messages", "Tin nhắn", msg],
  ] as const;
  return (
    <nav aria-label="Chính" className="hidden gap-6 self-stretch whitespace-nowrap text-[13px] font-medium leading-[19.5px] xl:flex">
      {items.map(([to, text, on]) => (
        <Link key={to} to={to} aria-current={on ? "page" : undefined} className={`flex items-center gap-2 ${on ? "text-primary" : "text-muted hover:text-text"}`}>
          <span className={on ? "relative after:absolute after:inset-x-0 after:-bottom-1.5 after:h-0.5 after:bg-primary" : ""}>{text}</span>{to === "/messages" && unread > 0 && <><Count n={unread} /><span className="sr-only"> tin chưa đọc</span></>}
        </Link>
      ))}
      <a href="/auth/lms" target="_blank" rel="noopener" className="flex items-center text-muted hover:text-text">Learning Portal</a>
    </nav>
  );
}

/** Thanh phụ (desktop) khi đang ở trong một cộng đồng. */
function CommunityBar({ communities }: { communities: CommunitiesResult | null }) {
  const { cur } = useWhere();
  const c = communities?.state === "ok" ? communities.items.find((x) => x.id === cur) : undefined;
  if (!c) return null;
  return (
    <nav aria-label="Khu vực cộng đồng" className="mx-4 mt-3 hidden items-center gap-6 px-4 lg:flex xl:mx-8">
      <div className="flex min-w-0 items-center gap-3"><Cover community={c} className="h-9 shrink-0 rounded-lg" /><span className="truncate font-bold">{c.name}</span></div>
      <div className="flex shrink-0 gap-1">
        <Areas id={c.id} className={({ isActive }) => `flex min-h-10 items-center gap-2 rounded-xl px-4 text-sm ${isActive ? "bg-tint font-bold text-primary" : "font-medium hover:bg-soft"}`} />
      </div>
    </nav>
  );
}

const menuCls = ({ isActive }: { isActive: boolean }) =>
  `flex min-h-11 items-center gap-3 rounded-xl px-3 text-[0.9375rem] ${isActive ? "bg-tint font-bold text-primary" : "hover:bg-soft"}`;

/** Menu mobile: điều hướng chung, rồi các cộng đồng của tôi; cộng đồng đang mở xổ ra các khu vực của nó. */
function Drawer({ communities, unread, onNavigate }: { communities: CommunitiesResult | null; unread: number; onNavigate: () => void }) {
  const { cur } = useWhere();
  const items = communities?.state === "ok" ? communities.items : [];
  return (
    <nav aria-label="Cộng đồng" className="px-3 pb-4" onClick={onNavigate}>
      <div className="grid gap-1">
        <NavLink to="/" end className={menuCls}><Icon name="home" />Tổng quan</NavLink>
        <NavLink to="/groups" className={menuCls}><Icon name="people" />Tất cả cộng đồng</NavLink>
        <NavLink to="/messages" className={menuCls}><Icon name="chat" />Tin nhắn{unread > 0 && <><Count n={unread} className="ml-auto" /><span className="sr-only"> tin chưa đọc</span></>}</NavLink>
        <NavLink to="/search" className={menuCls}><Icon name="search" />Tìm kiếm</NavLink>
        <a href="/auth/lms" target="_blank" rel="noopener" className={`${menuCls({ isActive: false })} pl-11`}>Learning Portal</a>
      </div>
      <p className="mx-3 mt-4 border-t border-border pt-4 pb-2 text-sm font-bold">Cộng đồng của tôi</p>
      {communities === null && <p className="px-3 text-sm">Đang tải…</p>}
      {communities?.state === "error" && <p className="px-3 text-sm">Không tải được danh sách cộng đồng.</p>}
      {communities?.state === "ok" && items.length === 0 && <p className="px-3 text-sm">Chưa tham gia cộng đồng nào.</p>}
      <ul className="grid gap-1">
        {items.map((c) => (
          <li key={c.id}>
            <Link to={`/c/${c.id}`} aria-current={c.id === cur ? "true" : undefined} className={`flex min-h-11 items-center gap-3 rounded-xl px-3 py-1.5 text-[0.9375rem] hover:bg-soft ${c.id === cur ? "font-bold" : ""}`}>
              <Cover community={c} className="h-8 shrink-0 rounded-md" /><span className="min-w-0 break-words">{c.name}</span>
            </Link>
            {c.id === cur && <div className="mt-1 mb-2 ml-7 grid gap-1 border-l border-border pl-3"><Areas id={c.id} className={menuCls} /></div>}
          </li>
        ))}
      </ul>
    </nav>
  );
}

/**
 * Thu gọn thanh trên khi đã cuộn quá 24px, dù cuộn cả trang hay một khung trong nội dung (khung cuộn sau cùng quyết định). Đổi trang thì về như đầu.
 * Chỉ tính sau khi người dùng chạm vào trang: khung chat tự cuộn xuống cuối lúc mở.
 */
function useCompact(scroller: React.RefObject<HTMLElement | null>, path: string): boolean {
  const [at, setAt] = useState<string | null>(null);
  useEffect(() => {
    let used = false;
    let last: Element | null = null;
    const use = () => { used = true; };
    const scroll = (e: Event) => {
      const el = e.target instanceof Element ? e.target : document.documentElement;
      if (!used || (el !== document.documentElement && (!scroller.current?.contains(el) || el.matches("textarea, [role=listbox]")))) return;
      if (el !== last && el.scrollHeight <= el.clientHeight) return; // khối mã cuộn ngang
      last = el;
      setAt(el.scrollTop > 24 ? path : null);
    };
    const inputs = ["wheel", "touchmove", "pointerdown", "keydown"];
    inputs.forEach((t) => document.addEventListener(t, use, { passive: true, capture: true }));
    document.addEventListener("scroll", scroll, { passive: true, capture: true });
    return () => { inputs.forEach((t) => document.removeEventListener(t, use, { capture: true })); document.removeEventListener("scroll", scroll, { capture: true }); };
  }, [scroller, path]);
  return at === path;
}

/** Bề rộng thanh cuộn của máy (0 trên điện thoại và macOS mặc định), đổi theo mức zoom. */
function useScrollbarWidth(bar: React.RefObject<HTMLElement | null>) {
  useEffect(() => {
    const measure = () => {
      const box = document.createElement("div");
      box.className = "invisible absolute h-10 w-10 overflow-y-scroll";
      document.body.append(box);
      bar.current?.style.setProperty("--scrollbar", `${box.offsetWidth - box.clientWidth}px`);
      box.remove();
    };
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [bar]);
}

export function Shell({ me, children }: { me: MeResult | null; children: React.ReactNode }) {
  const [communities, setCommunities] = useState<CommunitiesResult | null>(null);
  const [open, setOpen] = useState(false);
  const [opened, setOpened] = useState<Opened | null>(null);
  const openedCtx = useMemo(() => ({ opened, report: setOpened }), [opened]);
  const searchRef = useRef<HTMLInputElement>(null);
  const mainRef = useRef<HTMLElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLButtonElement>(null);
  const loc = useLocation();
  const first = useRef(true);
  const authed = me?.state === "authenticated";
  const unread = useUnread("/api/chat/unread-count", authed);
  // Trang chat chiếm trọn chiều cao màn hình, tự cuộn bên trong và tự quản lý focus (3 màn trên mobile).
  const chat = useMatch("/c/:id/chat/*") !== null;
  // Các đường dẫn chỉ để chuyển tới phòng chat cũng không có chân trang, để nó không nháy lên rồi mất.
  const footer = me !== null && !chat && !/^\/(messages\/?$|chat-topics\/)/.test(loc.pathname);
  // Trang chủ: thanh kính nổi đè lên ảnh đầu trang, nội dung cuộn bên dưới nó.
  const home = loc.pathname === "/";
  const bar = useRef<HTMLElement>(null);
  const compact = useCompact(scrollRef, loc.pathname);
  useScrollbarWidth(bar);

  useEffect(() => {
    if (!authed) return;
    const ctl = new AbortController();
    void fetchCommunities(ctl.signal).then((r) => { if (!ctl.signal.aborted) setCommunities(r); });
    return () => ctl.abort();
  }, [authed]);

  // Đổi trang (không phải lần đầu) ⇒ đưa focus vào vùng nội dung để người dùng bàn phím/trình đọc màn hình không bị bỏ lại ở liên kết cũ.
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    if (chat || !mainRef.current) return;
    if (scrollRef.current) scrollRef.current.scrollTop = 0; // desktop: cuộn nằm trong khung nội dung, không phải ở document
    mainRef.current.focus({ preventScroll: false });
  }, [loc.pathname, chat]);

  // Phím tắt "/" focus ô tìm kiếm (không kích hoạt khi đang gõ trong ô nhập).
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (e.key !== "/" || e.ctrlKey || e.metaKey || e.altKey) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName))) return;
      e.preventDefault();
      searchRef.current?.focus();
    };
    document.addEventListener("keydown", h);
    return () => document.removeEventListener("keydown", h);
  }, []);

  // Esc đóng sidebar dạng overlay.
  useEffect(() => {
    if (!open) return;
    const h = (e: KeyboardEvent) => { if (e.key === "Escape") { setOpen(false); menuRef.current?.focus(); } };
    document.addEventListener("keydown", h);
    return () => document.removeEventListener("keydown", h);
  }, [open]);

  return (
    <MeCtx.Provider value={me}><CommunitiesCtx.Provider value={communities}><OpenedCtx.Provider value={openedCtx}>
      <a href="#main" className="sr-only focus:not-sr-only focus:absolute focus:left-2 focus:top-2 focus:z-50 focus:rounded-xl focus:bg-surface focus:p-3">
        Bỏ qua đến nội dung chính
      </a>
      <div className={`relative flex flex-col ${authed ? `lg:h-dvh lg:min-h-[34rem] ${chat ? "h-dvh min-h-[34rem]" : "min-h-dvh"}` : "min-h-dvh"}`}>
        <header ref={bar} data-panes={authed || undefined} data-compact={compact || undefined} className={`glass topbar z-20 flex shrink-0 items-center gap-1 sm:gap-2 lg:gap-4 xl:gap-6 ${home ? "fixed left-0 top-0" : "sticky top-(--top)"}`}>
          {authed && (
            <button ref={menuRef} type="button" className={`${iconBtn} -ml-2.5 xl:hidden`} aria-expanded={open} aria-controls={open ? "sidebar" : undefined} onClick={() => setOpen((o) => !o)}>
              <Icon name="menu" className="h-6 w-6" /><span className="sr-only">Cộng đồng</span>
            </button>
          )}
          <Logo />
          {authed && <div className="flex flex-1 justify-center self-stretch"><MainNav unread={unread} /></div>}
          {authed ? <div className="flex shrink-0 items-center gap-1 sm:gap-2"><GlobalSearch inputRef={searchRef} /><Bell /><Account id={me.me.id} name={me.me.display_name} role={me.me.role} /></div>
            : me?.state === "anonymous" ? <Button asChild className="ml-auto max-sm:px-3"><a href="/auth/login" aria-label="Đăng nhập bằng tài khoản LMS">Đăng nhập</a></Button> : null}
        </header>
        {authed && open && (
          <>
            <div aria-hidden="true" className="fixed inset-0 z-30 bg-black/50 xl:hidden" onClick={() => setOpen(false)} />
            <div id="sidebar" className="fixed inset-y-0 left-0 z-40 w-[19rem] max-w-[90vw] overflow-y-auto bg-surface pt-2 xl:hidden">
              <div className="flex justify-end px-3"><button type="button" className={iconBtn} onClick={() => { setOpen(false); menuRef.current?.focus(); }}><Icon name="close" /><span className="sr-only">Đóng menu</span></button></div>
              <Drawer communities={communities} unread={unread} onNavigate={() => setOpen(false)} />
            </div>
          </>
        )}
        {authed && <CommunityBar communities={communities} />}
        {/* Khung cuộn (từ lg, khi đã đăng nhập) chứa cả nội dung và chân trang. `scroller` để cột bên trái của Split biết chiều cao khung. */}
        <div ref={scrollRef} className={`relative flex min-h-0 flex-1 flex-col ${authed ? "scroller lg:overflow-y-auto" : ""} ${home ? "lg:scroll-pt-24" : ""}`}>
          <main id="main" ref={mainRef} tabIndex={-1} className={`relative outline-none ${footer ? "shrink-0 pb-8" : "min-h-0 flex-1"}`}>{children}</main>
          {footer && <SiteFooter authed={authed} />}
        </div>
      </div>
    </OpenedCtx.Provider></CommunitiesCtx.Provider></MeCtx.Provider>
  );
}
