import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Link, NavLink, useLocation, useMatch, useNavigationType, useNavigate } from "react-router-dom";
import logoBlue from "@/assets/brand/tuv-nord-electric-blue.webp";
import { Icon } from "@/components/Icon";
import { Initials } from "@/components/Initials";
import { CommunityList } from "@/components/Communities";
import { Inbox } from "@/components/Inbox";
import { SiteFooter } from "@/components/SiteFooter";
import { Button } from "@/components/ui/button";
import { columnCls } from "@/components/ui/kit";
import { call, fetchCommunities, type CommunitiesResult, type CommunityUnread, type MeResult } from "@/lib/api";
import { lms } from "@/lib/lms";
import { useTrail } from "@/lib/trail";
import { useManages } from "@/pages/CategoriesPage";
import { ModLink } from "@/pages/ModerationPage";

const CommunitiesCtx = createContext<CommunitiesResult | null>(null);
export const useCommunities = () => useContext(CommunitiesCtx);
const MeCtx = createContext<MeResult | null>(null);
export const useMe = () => useContext(MeCtx);

/** Trang câu hỏi / chủ đề chỉ có id bài: tải xong thì báo cộng đồng để thanh phụ và cột trái biết đang ở đâu. */
export interface Opened { path: string; community: string; kind: "q" | "t" }
const OpenedCtx = createContext<{ opened: Opened | null; report: (o: Opened) => void }>({ opened: null, report: () => undefined });
export const useOpened = () => useContext(OpenedCtx);

type Unread = Record<string, CommunityUnread>;
const UnreadCtx = createContext<Unread>({});
/** Chưa đọc theo cộng đồng; cộng đồng không có gì mới thì không có trong bảng. */
export const useUnread = () => useContext(UnreadCtx);

/** Hỏi lại mỗi phút và mỗi lần đổi trang; thêm một lần sau 3 giây vì trang vừa mở có thể vừa đánh dấu đã đọc, và khi phòng trò chuyện vừa báo đã đọc. */
function useUnreadPoll(enabled: boolean, path: string): Unread {
  const [u, setU] = useState<Unread>({});
  const some = useRef(false);
  useEffect(() => { some.current = Object.values(u).some((x) => x.messages > 0); }, [u]);
  useEffect(() => {
    if (!enabled) return;
    const ctl = new AbortController();
    const load = () => void call<CommunityUnread[]>("GET", "/api/unread", undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setU(Object.fromEntries(r.data.map((x) => [x.community_id, x]))); });
    load();
    const soon = setTimeout(load, 3000), t = setInterval(load, 60_000);
    const read = () => { if (some.current) load(); };
    window.addEventListener("chat:read", read);
    return () => { ctl.abort(); clearTimeout(soon); clearInterval(t); window.removeEventListener("chat:read", read); };
  }, [enabled, path]);
  return u;
}
export const useTotal = (k: "notifications" | "messages") => Object.values(useUnread()).reduce((n, x) => n + x[k], 0);
const Count = ({ n, className = "" }: { n: number; className?: string }) => <span className={`min-w-5 rounded-full bg-primary px-1 text-center text-xs font-bold leading-5 text-on-primary ${className}`}>{n > 99 ? "99+" : n}</span>;
const iconBtn = "relative flex h-11 w-11 shrink-0 items-center justify-center rounded-xl hover:bg-soft";

const countLabel = (name: string, n: number) => (n > 0 ? `${name}, ${n} chưa đọc` : name);

function Bell() {
  const { pathname } = useLocation();
  const n = useTotal("notifications");
  const on = pathname === "/notifications";
  return (
    <Link to="/notifications" aria-label={countLabel("Thông báo", n)} title="Thông báo" aria-current={on ? "page" : undefined} className={`${iconBtn} ${on ? "text-primary" : ""}`}>
      <Icon name="bell" className="h-6 w-6" />{n > 0 && <Count n={n} className="absolute right-0 top-0" />}
    </Link>
  );
}

/** Phong thư: mở danh sách tin chưa đọc ở mọi cộng đồng. Dưới sm khối này rộng bằng cả thanh trên. */
function Mail() {
  const { open, setOpen, box, btn } = usePopover();
  const { pathname } = useLocation();
  const { inChat } = useWhere();
  const n = useTotal("messages");
  return (
    <div ref={box} className="sm:relative">
      <button ref={btn} type="button" aria-label={countLabel("Tin nhắn", n)} title="Tin nhắn" aria-expanded={open} aria-controls={open ? "mail-menu" : undefined} onClick={() => setOpen((o) => !o)} className={`${iconBtn} ${open || inChat || pathname === "/messages" ? "text-primary" : ""}`}>
        <Icon name="mail" className="h-6 w-6" />{n > 0 && <Count n={n} className="absolute right-0 top-0" />}
      </button>
      {open && (
        <div id="mail-menu" role="region" aria-label="Tin nhắn mới" className="absolute top-full right-0 z-40 mt-2 max-h-[min(70dvh,36rem)] overflow-y-auto rounded-2xl border border-border bg-surface p-2 shadow-lg max-sm:left-0 sm:w-[26rem]">
          <Inbox onPick={() => setOpen(false)} />
        </div>
      )}
    </div>
  );
}

function Logo() {
  return (
    <Link to="/" aria-label="TUV NORD Learning Community" className="flex min-h-11 shrink-0 flex-col justify-center gap-1 sm:flex-row sm:items-center sm:gap-3">
      <img src={logoBlue} alt="TUV NORD" width={480} height={73} className="h-auto w-24 max-[359px]:w-20 sm:w-[150px]" />
      <span className="whitespace-nowrap text-[10.5px] font-medium leading-3 text-muted max-[359px]:hidden sm:text-sm sm:leading-5">Learning Community</span>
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

/** Khối thả xuống từ một nút: Tab đi qua bình thường; Esc, bấm hoặc chuyển tiêu điểm ra ngoài thì đóng. */
function usePopover() {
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
  return { open, setOpen, box, btn };
}

/** Ảnh và tên ở góc phải; bấm để mở menu, các mục của LMS xếp như ở LMS. */
function Account({ id, name, role }: { id: string; name: string; role: string }) {
  const { open, setOpen, box, btn } = usePopover();
  const manages = useManages();
  const row = "flex min-h-11 w-full items-center gap-3 rounded-lg px-3 text-left text-sm hover:bg-soft";
  return (
    <div ref={box} role="region" aria-label="Tài khoản" className="relative">
      <button ref={btn} type="button" aria-expanded={open} aria-controls={open ? "account-menu" : undefined} onClick={() => setOpen((o) => !o)} className="flex min-h-11 min-w-11 items-center justify-center gap-2 rounded-full px-1 hover:bg-white/70">
        <Initials id={id} name={name} className="!h-8 !w-8 !text-xs" /><span className="sr-only">Tài khoản của {name}</span>
        <span aria-hidden="true" className="hidden max-w-24 text-left xl:block min-[1440px]:max-w-40"><span className="block truncate text-sm font-medium leading-5">{name}</span>{ROLES[role] && <span className="block truncate text-[11px] leading-[14px] text-muted">{ROLES[role]}</span>}</span><Icon name="down" className="h-4 w-4 max-sm:hidden" />
      </button>
      {open && (
        <div id="account-menu" className="absolute right-0 top-full z-40 mt-2 w-64 rounded-2xl border border-border bg-surface p-2 shadow-lg">
          <p className="break-words px-3 pt-1 pb-2 text-sm font-bold">{name}</p>
          <a href={lms.account} className={row}><Icon name="user" />Hồ sơ</a>
          {ROLES[role] && role !== "learner" && <a href={lms.dashboard} className={row}><Icon name="gauge" />Quản trị</a>}
          <a href={lms.learning} className={row}><Icon name="book" />Học tập của tôi</a>
          <a href={lms.certificates} className={row}><Icon name="award" />Chứng nhận</a>
          <Link to="/me/avatar" onClick={() => setOpen(false)} className={row}><Icon name="pen" />Đổi ảnh đại diện</Link>
          {manages && <Link to="/categories" onClick={() => setOpen(false)} className={row}><Icon name="forum" />Quản lý chuyên mục</Link>}
          <button type="button" onClick={() => void logout()} className={row}><Icon name="logout" />Đăng xuất</button>
        </div>
      )}
    </div>
  );
}

/** Đang ở cộng đồng nào, khu vực nào. Trang /q/:id và /t/:id chỉ biết sau khi bài tải xong. */
export function useWhere() {
  const { pathname } = useLocation();
  const { opened } = useOpened();
  const inUrl = useMatch("/c/:id/*")?.params.id;
  const here = opened?.path === pathname ? opened : null;
  return { cur: inUrl ?? here?.community, kind: here?.kind, inChat: useMatch("/c/:id/chat/*") !== null };
}

/** Các khu vực của một cộng đồng. */
function Areas({ id, className }: { id: string; className: (s: { isActive: boolean }) => string }) {
  const { kind } = useWhere();
  return (
    <>
      <NavLink to={`/c/${id}`} end className={(x) => className({ isActive: x.isActive || kind === "q" })}><Icon name="help" />Hỏi &amp; Đáp</NavLink>
      <NavLink to={`/c/${id}/forum`} className={(x) => className({ isActive: x.isActive || kind === "t" })}><Icon name="forum" />Diễn đàn</NavLink>
      <NavLink to={`/c/${id}/chat`} className={className}><Icon name="chat" />Trò chuyện{useUnread()[id]?.messages ? <><span aria-hidden="true" className="h-2 w-2 rounded-full bg-primary" /><span className="sr-only">, có tin nhắn mới</span></> : null}</NavLink>
      <ModLink communityId={id} className={className}><Icon name="shield" />Kiểm duyệt</ModLink>
    </>
  );
}

/** Cùng các mục và thứ tự với menu của LMS. Mọi trang của Community đều thuộc mục "Cộng đồng". */
const NAV = [["Về chúng tôi", lms.about], ["Khóa học", lms.courses], ["Cộng đồng", "/"], ["Thư viện", lms.library]] as const;
/** Trang chủ LMS mở thẻ mới: cùng thẻ thì LMS cuộn về vị trí cũ (ScrollRestoration nhớ trong sessionStorage của thẻ); noopener để thẻ mới không chép sessionStorage đó. */
const HOME = { href: lms.home, target: "_blank", rel: "noopener" };

function MainNav() {
  const { pathname } = useLocation();
  const cls = "flex items-center text-muted hover:text-text";
  return (
    <nav aria-label="Chính" className="hidden gap-6 self-stretch whitespace-nowrap text-[13px] font-medium leading-[19.5px] xl:flex">
      <a {...HOME} aria-label="Trang chủ" title="Trang chủ" className={`${cls} pointer-coarse:-mx-3 pointer-coarse:px-3`}><Icon name="home" /></a>
      {NAV.map(([text, to]) => to === "/"
        ? <Link key={to} to={to} aria-current={pathname === "/" ? "page" : "true"} className="flex items-center text-primary"><span className="relative after:absolute after:inset-x-0 after:-bottom-1.5 after:h-0.5 after:bg-primary">{text}</span></Link>
        : <a key={to} href={to} className={cls}>{text}</a>)}
    </nav>
  );
}

const menuCls = (on = false) => `flex min-h-11 items-center gap-3 rounded-xl px-3 text-[0.9375rem] ${on ? "bg-tint font-bold text-primary" : "hover:bg-soft"}`;

/** Menu dưới xl. */
function Menu() {
  const { pathname } = useLocation();
  const unread = useTotal("messages");
  const icons = { "Về chúng tôi": "info", "Khóa học": "book", "Cộng đồng": "people", "Thư viện": "file" } as const;
  return (
    <nav aria-label="Chính" className="grid gap-1 px-3 pb-4">
      <a {...HOME} className={menuCls()}><Icon name="home" />Trang chủ</a>
      {NAV.map(([text, to]) => to === "/"
        ? <Link key={to} to={to} aria-current={pathname === "/" ? "page" : "true"} className={menuCls(true)}><Icon name={icons[text]} />{text}</Link>
        : <a key={to} href={to} className={menuCls()}><Icon name={icons[text]} />{text}</a>)}
      <hr className="mx-3 my-2 border-border" />
      <NavLink to="/messages" className={menuCls()}><Icon name="mail" />Tin nhắn{unread > 0 && <><Count n={unread} className="ml-auto" /><span className="sr-only"> tin chưa đọc</span></>}</NavLink>
      <NavLink to="/search" className={({ isActive }) => menuCls(isActive)}><Icon name="search" />Tìm kiếm</NavLink>
    </nav>
  );
}

/** Ngăn trượt từ trái; nhận tiêu điểm khi mở để Tab đi tiếp vào trong. Bấm một liên kết thì đóng. */
function Sheet({ id, label, className, onClose, onNavigate, children }: { id: string; label: string; className: string; onClose: () => void; onNavigate: () => void; children: React.ReactNode }) {
  const close = useRef<HTMLButtonElement>(null);
  useEffect(() => close.current?.focus(), []);
  return (
    <>
      <div aria-hidden="true" className={`fixed inset-0 z-30 bg-black/50 ${className}`} onClick={onClose} />
      <div id={id} role="region" aria-label={label} data-pane className={`fixed inset-y-0 left-0 z-40 w-[19rem] max-w-[90vw] overflow-y-auto bg-surface pt-2 ${className}`} onClick={(e) => { if ((e.target as Element).closest("a")) onNavigate(); }}>
        <div className="flex justify-end px-3"><button ref={close} type="button" className={iconBtn} onClick={onClose}><Icon name="close" /><span className="sr-only">Đóng</span></button></div>
        {children}
      </div>
    </>
  );
}

/**
 * Thanh phía trên các trang cộng đồng: bên trái là nhãn của cột "Cộng đồng của tôi" (nút mở ngăn trượt khi không có cột đó: dưới lg và ở
 * phòng trò chuyện), rồi tên cộng đồng đang mở và các khu vực của nó.
 */
function CommunityBar({ communities, open, btn, onOpen }: { communities: CommunitiesResult | null; open: boolean; btn: React.RefObject<HTMLButtonElement | null>; onOpen: () => void }) {
  const { pathname } = useLocation();
  const { cur, inChat } = useWhere();
  const some = Object.keys(useUnread()).some((id) => id !== cur);
  if (!/^\/(groups|c|q|t)(\/|$)/.test(pathname)) return null;
  const c = communities?.state === "ok" ? communities.items.find((x) => x.id === cur) : undefined;
  return (
    <div role="region" aria-label="Cộng đồng đang mở" className="mx-3 mt-3 flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1 sm:mx-4 lg:mx-8 lg:flex-nowrap">
      <div className={inChat ? "shrink-0" : columnCls}>
        {!inChat && <Link to="/groups" className="hidden min-h-10 items-center px-4 text-lg font-bold tracking-tight hover:text-primary lg:flex">Cộng đồng của tôi</Link>}
        <button ref={btn} type="button" aria-expanded={open} aria-controls={open ? "my-sheet" : undefined} onClick={onOpen} className={`flex min-h-11 items-center gap-2 rounded-xl border border-border bg-surface px-3 text-sm font-medium hover:bg-soft ${inChat ? "" : "lg:hidden"}`}>
          <Icon name="people" />Cộng đồng của tôi{some && <><Icon name="bell" className="h-4 w-4 text-primary" /><span className="sr-only">, cộng đồng khác có tin mới</span></>}
        </button>
      </div>
      {c && <p title={c.name} className="min-w-0 flex-1 truncate font-bold">{c.name}</p>}
      {pathname !== "/groups" && (
        <nav aria-label="Khu vực cộng đồng" className="flex min-h-12 min-w-0 basis-full items-center gap-1 overflow-x-auto p-0.5 lg:shrink-0 lg:basis-auto">
          {cur && <Areas id={cur} className={({ isActive }) => `flex min-h-10 shrink-0 items-center gap-2 rounded-xl px-2 text-[13px] pointer-coarse:min-h-11 sm:px-3 sm:text-sm xl:px-4 max-sm:[&>svg]:hidden ${isActive ? "bg-tint font-bold text-primary" : "font-medium hover:bg-soft"}`} />}
        </nav>
      )}
    </div>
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

/** Khóa của mục lịch sử hiện tại, do React Router đặt (trang mở đầu tiên thì chưa có). */
const historyKey = () => `${(window.history.state as { key?: string } | null)?.key ?? ""}${window.location.pathname}`;

export function Shell({ me, children }: { me: MeResult | null; children: React.ReactNode }) {
  const [communities, setCommunities] = useState<CommunitiesResult | null>(null);
  const [open, setOpen] = useState<"menu" | "mine" | null>(null);
  const [opened, setOpened] = useState<Opened | null>(null);
  const openedCtx = useMemo(() => ({ opened, report: setOpened }), [opened]);
  const searchRef = useRef<HTMLInputElement>(null);
  const mainRef = useRef<HTMLElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLButtonElement>(null);
  const mineRef = useRef<HTMLButtonElement>(null);
  /**
   * Vị trí cuộn của khung nội dung (từ lg) và của cả trang (màn hình nhỏ) theo từng mục lịch sử. Không dựa vào trình duyệt: nó không nhớ cho
   * khung nội dung, và trả vị trí của trang trước khi danh sách hiện lại nên lệch khi danh sách dài hơn bài đang đọc.
   */
  const places = useRef(new Map<string, [number, number]>());
  const shown = useRef("");
  const remember = useCallback(() => {
    // Trình duyệt đã lùi mà giao diện chưa đổi kịp thì vị trí lúc này không thuộc về trang nào.
    if (shown.current === historyKey()) places.current.set(shown.current, [scrollRef.current?.scrollTop ?? 0, window.scrollY]);
  }, []);
  useEffect(() => {
    window.addEventListener("scroll", remember, { passive: true });
    return () => window.removeEventListener("scroll", remember);
  }, [remember]);
  const loc = useLocation();
  const type = useNavigationType();
  const left = useRef(loc.pathname);
  useTrail();
  const authed = me?.state === "authenticated";
  const unread = useUnreadPoll(authed, loc.pathname);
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
  // Quay lại thì về đúng chỗ đang đọc và focus vào liên kết đã bấm, để Tab đi tiếp từ đó chứ không nhảy về đầu trang.
  useLayoutEffect(() => {
    const was = left.current;
    left.current = loc.pathname;
    shown.current = historyKey();
    if (was === loc.pathname || chat || !mainRef.current) return;
    const back = type === "POP";
    const [inner, page] = places.current.get(historyKey()) ?? [0, back ? null : 0]; // quay lại sau khi tải lại trang: để trình duyệt lo
    if (scrollRef.current) scrollRef.current.scrollTop = inner;
    if (page !== null) document.documentElement.scrollTop = page;
    const opened = back ? [...mainRef.current.querySelectorAll("a")].find((e) => e.getAttribute("href") === was && e.offsetParent !== null) : undefined;
    (opened ?? mainRef.current).focus({ preventScroll: true });
  }, [loc, chat, type]);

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

  const close = useCallback(() => { (open === "mine" ? mineRef : menuRef).current?.focus(); setOpen(null); }, [open]);
  // Esc đóng ngăn trượt.
  useEffect(() => {
    if (!open) return;
    const h = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
    document.addEventListener("keydown", h);
    return () => document.removeEventListener("keydown", h);
  }, [open, close]);

  return (
    <MeCtx.Provider value={me}><CommunitiesCtx.Provider value={communities}><UnreadCtx.Provider value={unread}><OpenedCtx.Provider value={openedCtx}>
      <a href="#main" className="sr-only focus:not-sr-only focus:absolute focus:left-2 focus:top-2 focus:z-50 focus:rounded-xl focus:bg-surface focus:p-3">
        Bỏ qua đến nội dung chính
      </a>
      <div className={`relative flex flex-col ${authed ? `lg:h-dvh lg:min-h-[34rem] ${chat ? "h-dvh min-h-[34rem]" : "min-h-dvh"}` : "min-h-dvh"}`}>
        <header ref={bar} data-panes={authed || undefined} data-compact={compact || undefined} className={`glass topbar z-20 flex shrink-0 items-center gap-1 sm:gap-2 lg:gap-4 min-[1440px]:gap-6 ${home ? "fixed left-0 top-0" : "sticky top-(--top)"}`}>
          {authed && (
            <button ref={menuRef} type="button" className={`${iconBtn} -ml-2.5 xl:hidden`} aria-expanded={open === "menu"} aria-controls={open === "menu" ? "sidebar" : undefined} onClick={() => setOpen("menu")}>
              <Icon name="menu" className="h-6 w-6" /><span className="sr-only">Menu</span>
            </button>
          )}
          <Logo />
          {authed && <div className="flex flex-1 justify-center self-stretch"><MainNav /></div>}
          {authed ? <div className="flex shrink-0 items-center gap-1 sm:gap-2"><GlobalSearch inputRef={searchRef} /><div className="flex"><Mail /><Bell /></div><Account id={me.me.id} name={me.me.display_name} role={me.me.role} /></div>
            : me?.state === "anonymous" ? <Button asChild className="ml-auto max-sm:px-3"><a href="/auth/login" aria-label="Đăng nhập bằng tài khoản LMS">Đăng nhập</a></Button> : null}
        </header>
        {authed && open === "menu" && <Sheet id="sidebar" label="Menu" className="xl:hidden" onClose={close} onNavigate={() => setOpen(null)}><Menu /></Sheet>}
        {authed && open === "mine" && (
          <Sheet id="my-sheet" label="Đổi cộng đồng" className={chat ? "" : "lg:hidden"} onClose={close} onNavigate={() => setOpen(null)}>
            <p className="px-5 pb-2 text-lg font-bold"><Link to="/groups" className="hover:text-primary">Cộng đồng của tôi</Link></p>
            <div className="px-2 pb-4"><CommunityList /></div>
          </Sheet>
        )}
        {authed && <CommunityBar communities={communities} open={open === "mine"} btn={mineRef} onOpen={() => setOpen("mine")} />}
        {/* Khung cuộn (từ lg, khi đã đăng nhập) chứa cả nội dung và chân trang. `scroller` để cột bên trái của Split biết chiều cao khung. */}
        <div ref={scrollRef} onScroll={(e) => { if (e.target === e.currentTarget) remember(); }} className={`relative flex min-h-0 flex-1 flex-col ${authed ? "scroller lg:overflow-y-auto" : ""} ${home ? "lg:scroll-pt-24" : ""}`}>
          <main id="main" ref={mainRef} tabIndex={-1} className={`relative outline-none ${footer ? "shrink-0 pb-8" : "min-h-0 flex-1"}`}>{children}</main>
          {footer && <SiteFooter authed={authed} />}
        </div>
      </div>
    </OpenedCtx.Provider></UnreadCtx.Provider></CommunitiesCtx.Provider></MeCtx.Provider>
  );
}
