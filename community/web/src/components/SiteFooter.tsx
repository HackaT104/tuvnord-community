import { useEffect, useRef } from "react";

const LMS = "https://lms.tuvnordvn.com";
const EMAIL = ["supportelearning", "@tuvnord.vn"] as const;
const LINKS = [["Khóa học", `${LMS}/courses`], ["Thư viện", `${LMS}/library`], ["Về chúng tôi", `${LMS}/about`]] as const;
const DELAYS = [90, 160, 230, 300];

const delay = (ms: number) => ({ "--reveal-delay": `${ms}ms` }) as React.CSSProperties;
/** `arrow-up-right` của Lucide (ISC). */
const Arrow = () => <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d="M7 7h10v10M7 17 17 7" /></svg>;

/** Chân trang giống LMS (footer.css). Từng khối `.reveal` hiện dần khi cuộn tới; cuộn hết trang thì hiện tất cả. */
export function SiteFooter({ authed }: { authed: boolean }) {
  const root = useRef<HTMLElement>(null);
  useEffect(() => {
    const items = [...(root.current?.querySelectorAll(".reveal") ?? [])];
    const show = (el: Element) => el.classList.add("is-visible");
    if (!("IntersectionObserver" in window)) { items.forEach(show); return; }
    const each = new IntersectionObserver((seen) => seen.forEach((e) => { if (e.isIntersecting) { show(e.target); each.unobserve(e.target); } }), { threshold: 0.12, rootMargin: "0px 0px -10% 0px" });
    items.forEach((el) => each.observe(el));
    // Màn hình rất cao: khối email có thể nằm trọn trong 10% cuối và không bao giờ được tính là đã tới.
    const end = new IntersectionObserver((seen) => { if (seen.some((e) => e.isIntersecting)) { items.forEach(show); end.disconnect(); } }, { threshold: 0.9 });
    const last = root.current?.querySelector(".site-footer__bottom");
    if (last) end.observe(last);
    return () => { each.disconnect(); end.disconnect(); };
  }, []);
  const links = [...LINKS, authed ? (["Học tập của tôi", `${LMS}/my-learning`] as const) : (["Đăng nhập", "/auth/login"] as const)];
  return (
    <footer ref={root} className="site-footer shrink-0" aria-labelledby="footer-support">
      <span className="site-footer__word" aria-hidden="true">Learning Community</span>
      <div className="page-container site-footer__inner">
        <div className="site-footer__top">
          <div className="reveal site-footer__support">
            <p id="footer-support" className="site-footer__label">Hỗ trợ E-learning</p>
            <p className="site-footer__copy">Cần hỗ trợ trong quá trình học tập? Hãy liên hệ với đội ngũ E-learning của TUV NORD Việt Nam.</p>
          </div>
          <nav className="site-footer__nav" aria-label="Điều hướng chân trang">
            <ul>{links.map(([text, to], i) => <li key={i}><div className="reveal" style={delay(DELAYS[i])}><a href={to}>{text}<Arrow /></a></div></li>)}</ul>
          </nav>
        </div>
        <div className="reveal reveal--blur site-footer__contact" style={delay(160)}>
          <a className="site-footer__email" href={`mailto:${EMAIL.join("")}`} aria-label={`Gửi email cho bộ phận hỗ trợ E-learning: ${EMAIL.join("")}`}>
            <span className="site-footer__email-text"><span>{EMAIL[0]}</span><span>{EMAIL[1]}<Arrow /></span></span>
          </a>
        </div>
        <div className="site-footer__bottom"><p>© {new Date().getFullYear()} TUV NORD Việt Nam</p><p>TUV NORD Learning Community</p><p>Học tập · Kiến thức · Phát triển</p></div>
      </div>
    </footer>
  );
}
