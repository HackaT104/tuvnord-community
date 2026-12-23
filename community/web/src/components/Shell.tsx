import { createContext, useContext, useEffect, useMemo, useRef, useState } from "react";
import { Link, NavLink, useLocation, useMatch, useNavigate } from "react-router-dom";
import { Icon } from "@/components/Icon";
import { Initials } from "@/components/Initials";
import { Button } from "@/components/ui/button";
import { call, fetchCommunities, type CommunitiesResult, type MeResult } from "@/lib/api";
import { ModLink } from "@/pages/ModerationPage";

const CommunitiesCtx = createContext<CommunitiesResult | null>(null);
export const useCommunities = () => useContext(CommunitiesCtx);
const MeCtx = createContext<MeResult | null>(null);
export const useMe = () => useContext(MeCtx);

/** Trang câu hỏi / chủ đề chỉ có id bài: tải xong thì báo cộng đồng để thanh bên và danh sách bên trái biết đang ở đâu. */
export interface Opened { path: string; community: string; kind: "q" | "t" }
const OpenedCtx = createContext<{ opened: Opened | null; report: (o: Opened) => void }>({ opened: null, report: () => undefined });
export const useOpened = () => useContext(OpenedCtx);

/** Tổng tin chat chưa đọc (đã trừ phần tắt tiếng); hỏi lại mỗi phút như chuông thông báo. */
function ChatBadge() {
  const [n, setN] = useState(0);
  useEffect(() => {
    const ctl = new AbortController();
    const load = () => void call<{ unread_count: number }>("GET", "/api/chat/unread-count", undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setN(r.data.unread_count); });
    load();
    const t = setInterval(load, 60_000);
    return () => { ctl.abort(); clearInterval(t); };
  }, []);
  return n > 0 ? <p className="mx-3 mt-4 rounded-xl border border-white/20 bg-white/10 px-3 py-2 text-sm">Tin chat chưa đọc: {n > 99 ? "99+" : n}</p> : null;
}

function Bell() {
  const [n, setN] = useState(0);
  useEffect(() => {
    const ctl = new AbortController();
    const load = () => void call<{ unread_count: number }>("GET", "/api/notifications/unread-count", undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setN(r.data.unread_count); });
    load();
    const t = setInterval(load, 60_000);
    return () => { ctl.abort(); clearInterval(t); };
  }, []);
  return (
    <Link to="/notifications" aria-label={n > 0 ? `Thông báo, ${n} chưa đọc` : "Thông báo"} title="Thông báo" className="relative flex h-11 w-11 shrink-0 items-center justify-center rounded-xl hover:bg-white/15">
      <Icon name="bell" className="h-6 w-6" />
      {n > 0 && <span className="absolute right-0 top-0 min-w-5 rounded-full px-1 text-center text-xs font-bold leading-5 bg-[#c8f751] text-[#161b2c]">{n > 99 ? "99+" : n}</span>}
    </Link>
  );
}

function GlobalSearch({ inputRef, onNavigate }: { onNavigate: () => void; inputRef: React.RefObject<HTMLInputElement | null> }) {
  const nav = useNavigate();
  const m = useMatch("/c/:id/*");
  return (
    <form role="search" aria-label="Tìm nhanh" className="relative mx-3" onSubmit={(e) => {
      e.preventDefault();
      const q = new FormData(e.currentTarget).get("q");
      if (typeof q === "string" && q.trim()) { void nav(`/search?q=${encodeURIComponent(q.trim())}${m?.params.id ? `&c=${m.params.id}` : ""}`); onNavigate(); }
    }}>
      <label htmlFor="g-search" className="sr-only">Tìm kiếm (phím tắt: /)</label>
      <input id="g-search" ref={inputRef} name="q" maxLength={200} placeholder="Tìm kiếm" className="min-h-11 w-full rounded-xl border border-white/30 bg-white/10 py-2 pl-11 pr-11 text-sm text-white placeholder:text-white" />
      <Icon name="search" className="pointer-events-none absolute left-3.5 top-3 h-5 w-5" />
      <kbd aria-hidden="true" className="pointer-events-none absolute right-3 top-2.5 rounded-md bg-white/10 px-2 font-sans text-xs leading-6 pointer-coarse:hidden">/</kbd>
    </form>
  );
}

async function logout() {
  await call("POST", "/api/logout");
  try { sessionStorage.clear(); } catch { /* bỏ qua */ } // tin chat chưa gửi
  window.location.assign("/");
}

const menuCls = ({ isActive }: { isActive: boolean }) =>
  `flex min-h-11 items-center gap-3 rounded-xl px-3 text-[0.9375rem] ${isActive ? "bg-white/15 font-medium" : "hover:bg-white/10"}`;
const Label = ({ children }: { children: string }) => <p className="mx-3 mt-4 border-t border-white/20 pt-5 pb-2 text-xs font-semibold uppercase tracking-wider">{children}</p>;

/** Điều hướng chung, rồi các cộng đồng của tôi; cộng đồng đang mở xổ ra các khu vực của nó. */
function Sidebar({ communities, onNavigate }: { communities: CommunitiesResult | null; onNavigate: () => void }) {
  const { pathname } = useLocation();
  const { opened } = useOpened();
  const inUrl = useMatch("/c/:id/*")?.params.id;
  const here = opened?.path === pathname ? opened : null;
  const cur = inUrl ?? here?.community;
  const inChat = useMatch("/c/:id/chat/*") !== null; // trang chat đã có số theo từng kênh, luôn mới
  const items = communities?.state === "ok" ? communities.items : [];
  return (
    <nav aria-label="Cộng đồng" className="px-3 pt-3 pb-4" onClick={onNavigate}>
      <div className="grid gap-1">
        <NavLink to="/" end className={menuCls}><Icon name="home" />Trang chủ</NavLink>
      </div>
      <Label>Cộng đồng của tôi</Label>
      {communities === null && <p className="px-3 text-sm">Đang tải…</p>}
      {communities?.state === "error" && <p className="px-3 text-sm">Không tải được danh sách cộng đồng.</p>}
      {communities?.state === "ok" && items.length === 0 && <p className="px-3 text-sm">Chưa tham gia cộng đồng nào.</p>}
      <ul className="grid gap-1">
        {items.map((c) => (
          <li key={c.id}>
            <Link to={`/c/${c.id}`} aria-current={c.id === cur ? "true" : undefined} className={`flex min-h-11 items-center gap-3 rounded-xl px-3 py-1.5 text-[0.9375rem] hover:bg-white/10 ${c.id === cur ? "font-semibold" : ""}`}>
              <Initials id={c.id} name={c.name} square className="!h-8 !w-8 !rounded-lg !text-xs" /><span className="min-w-0 break-words">{c.name}</span>
            </Link>
            {c.id === cur && (
              <div className="mt-1 mb-2 ml-7 grid gap-1 border-l border-white/25 pl-3">
                <NavLink to={`/c/${c.id}`} end className={(x) => menuCls({ isActive: x.isActive || here?.kind === "q" })}><Icon name="help" />Hỏi &amp; Đáp</NavLink>
                <NavLink to={`/c/${c.id}/forum`} className={(x) => menuCls({ isActive: x.isActive || here?.kind === "t" })}><Icon name="forum" />Diễn đàn</NavLink>
                <NavLink to={`/c/${c.id}/chat`} className={menuCls}><Icon name="chat" />Trò chuyện</NavLink>
                <ModLink communityId={c.id} className={menuCls}><Icon name="shield" />Kiểm duyệt</ModLink>
              </div>
            )}
          </li>
        ))}
      </ul>
      {!inChat && <ChatBadge />}
    </nav>
  );
}

export function Shell({ me, children }: { me: MeResult | null; children: React.ReactNode }) {
  const [communities, setCommunities] = useState<CommunitiesResult | null>(null);
  const [open, setOpen] = useState(false);
  const [opened, setOpened] = useState<Opened | null>(null);
  const openedCtx = useMemo(() => ({ opened, report: setOpened }), [opened]);
  const searchRef = useRef<HTMLInputElement>(null);
  const mainRef = useRef<HTMLElement>(null);
  const menuRef = useRef<HTMLButtonElement>(null);
  const loc = useLocation();
  const first = useRef(true);
  const authed = me?.state === "authenticated";
  const name = me?.state === "authenticated" ? me.me.display_name : "";
  // Trang chat chiếm trọn chiều cao màn hình, tự cuộn bên trong và tự quản lý focus (3 màn trên mobile).
  const chat = useMatch("/c/:id/chat/*") !== null;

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
    mainRef.current.scrollTop = 0; // desktop: cuộn nằm trong tấm nội dung, không phải ở document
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
      <div className={`aurora flex flex-col ${authed ? `lg:grid lg:h-dvh lg:min-h-[34rem] lg:grid-cols-[17.5rem_minmax(0,1fr)] ${chat ? "h-dvh min-h-[34rem]" : "min-h-dvh"}` : "min-h-dvh"}`}>
        <div className="flex min-h-0 flex-col">
          <header className={`flex items-center gap-3 px-4 py-3 ${authed ? "lg:pt-6 lg:pr-3 lg:pl-6" : "lg:px-10 lg:py-6"}`}>
            {authed && (
              <button ref={menuRef} type="button" className="-ml-2 flex h-11 w-11 shrink-0 items-center justify-center rounded-xl hover:bg-white/15 lg:hidden" aria-expanded={open} aria-controls="sidebar" onClick={() => setOpen((o) => !o)}>
                <Icon name="menu" className="h-6 w-6" /><span className="sr-only">Cộng đồng</span>
              </button>
            )}
            <Link to="/" className="min-w-0 flex-1 leading-tight"><span className="block font-serif text-[1.375rem] font-semibold">TÜV NORD</span><span className="block text-xs">Learning Community</span></Link>
            {authed ? <Bell /> : me?.state === "anonymous" ? <Button asChild variant="secondary"><a href="/auth/login">Đăng nhập bằng tài khoản LMS</a></Button> : null}
          </header>
          {authed && (
            <>
              {open && <div aria-hidden="true" className="fixed inset-0 z-30 bg-black/50 lg:hidden" onClick={() => setOpen(false)} />}
              <div id="sidebar" className={`${open ? "aurora lg:bg-none fixed inset-y-0 left-0 z-40 flex w-[18rem] max-w-[90vw] pt-4" : "hidden"} min-h-0 flex-col lg:static lg:flex lg:w-auto lg:flex-1 lg:pt-3`}>
                <GlobalSearch inputRef={searchRef} onNavigate={() => setOpen(false)} />
                <div className="relative min-h-0 flex-1 overflow-y-auto"><Sidebar communities={communities} onNavigate={() => setOpen(false)} /></div>
                <div aria-label="Tài khoản" role="region" className="flex items-center gap-3 px-5 pt-3 pb-5">
                  <Initials id={me.me.id} name={name} />
                  <span className="min-w-0 flex-1 break-words text-sm font-medium">{name}</span>
                  <button type="button" onClick={() => void logout()} title="Đăng xuất" className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl hover:bg-white/15"><Icon name="logout" /><span className="sr-only">Đăng xuất</span></button>
                </div>
              </div>
            </>
          )}
        </div>
        <div className={`flex min-h-0 min-w-0 flex-1 flex-col ${authed ? "overflow-hidden rounded-t-3xl bg-bg text-text lg:rounded-tr-none lg:rounded-l-[1.75rem]" : ""}`}>
          <main id="main" ref={mainRef} tabIndex={-1} className={`relative flex-1 outline-none ${authed ? "min-h-0 lg:overflow-y-auto" : "px-4 lg:px-10"}`}>{children}</main>
          <footer className={authed ? "sr-only" : "px-4 py-5 text-sm lg:px-10"}>TÜV NORD Learning Community · Cộng đồng học tập dành cho học viên LMS</footer>
        </div>
      </div>
    </OpenedCtx.Provider></CommunitiesCtx.Provider></MeCtx.Provider>
  );
}
