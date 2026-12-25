import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { schemeDifference } from "./pixels";

const ok = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
const ME = { id: "u1", display_name: "Nguyễn Thị Ánh", role: "learner" };
const COMMS = [
  { id: "c1", kind: "course", slug: "iso", name: "Khóa ISO/IEC 27001 – Quản lý an toàn thông tin", role: "moderator", access: "full", member_count: 1204, cover_url: null },
  { id: "c2", kind: "organization", slug: "abc", name: "Công ty ABC", role: "member", access: "readonly", member_count: 1204, cover_url: null },
];
const TAGS = [{ id: "t1", slug: "iso27001", name: "ISO 27001" }, { id: "t2", slug: "rui-ro", name: "Đánh giá rủi ro" }];
const Q = (i: number, extra: object = {}) => ({ id: `q${i}`, author_id: "u2", author_name: "Trần Văn Bình", title: `Làm thế nào để đánh giá rủi ro tài sản thông tin số ${i}?`, status: "open", score: i, answer_count: i, has_accepted_answer: i === 1, tags: TAGS, last_activity_at: "2026-03-01T00:00:00Z", created_at: "2026-03-01T00:00:00Z", ...extra });
const QV = { ...Q(1), community_id: "c1", body_html: "<p>Tôi cần <strong>quy trình</strong> chuẩn: ệ ữ ặ ằ ẫ ơ ư đ Đ.</p><pre><code>x = 1</code></pre>", updated_at: "2026-03-01T00:00:00Z", accepted_answer_id: "a1" };
const ANS = [{ id: "a1", question_id: "q1", author_id: "u3", author_name: "Lê Thị Cúc", body_html: "<p>Dùng ma trận <em>khả năng × tác động</em>.</p>", score: 3, status: "visible", created_at: "2026-03-02T00:00:00Z", updated_at: "" }];
const CATS = [{ id: "k1", name: "Chia sẻ kinh nghiệm", parent_id: null, position: 1, posting: "everyone", slug: "kinh-nghiem", can_post: true }];
const MANAGED = COMMS.map((c, i) => ({ id: c.id, kind: c.kind, name: c.name, categories: i ? CATS : [...CATS, { ...CATS[0], id: "k2", name: "Thông báo của ban tổ chức khóa học và giảng viên phụ trách", posting: "staff" }] }));
const TOPIC = { id: "t1", community_id: "c1", category_id: "k1", author_id: "u2", author_name: "Trần Văn Bình", title: "Thảo luận về phạm vi ISMS", status: "open", pinned: false, post_count: 1, created_at: "2026-03-01T00:00:00Z" };
const POST = { id: "p1", topic_id: "t1", post_number: 1, reply_to_post_number: null, author_id: "u2", author_name: "Trần Văn Bình", body_html: "<p>Nên bắt đầu từ danh mục tài sản.</p>", status: "visible", like_count: 2, created_at: "2026-03-01T00:00:00Z", updated_at: "" };
const NOTES = { unread_count: 2, next_before: null, items: [
  { id: 2, community_id: "c1", type: "answer", actor_name: "Lê Thị Cúc", title: "Đánh giá rủi ro tài sản", object_kind: "question", object_id: "q1", read: false, count: 1, created_at: "2026-03-02T00:00:00Z" },
  { id: 1, community_id: "c1", type: "accepted", actor_name: null, title: "Đánh giá rủi ro tài sản", object_kind: "question", object_id: "q1", read: true, count: 1, created_at: "2026-03-01T00:00:00Z" },
] };
const REVIEW = { next_before: null, items: [{ id: 7, attachments: [], kind: "flag", target_kind: "question", target_id: "q1", object_kind: "question", object_id: "q1", status: "pending", flag_count: 3, reasons: ["Quảng cáo"], snapshot: "Nội dung lúc báo cáo", current_excerpt: "Nội dung đã sửa", current_status: "hidden", author_name: "Trần Văn Bình", created_at: "" }] };

async function mockAll(page: Page) {
  const r = (re: RegExp | string, body: unknown, status = 200) => page.route(re, (x) => x.fulfill(status === 200 ? ok(body) : { status, body: "{}" }));
  await r("**/api/me", ME);
  await r("**/api/communities", COMMS);
  await r(/\/api\/avatars\?.*/, [{ user_id: "u2", avatar: 7 }]);
  await r("**/api/notifications/unread-count", { unread_count: 2 });
  await r(/\/api\/notifications(\?.*)?$/, NOTES);
  await r(/\/api\/communities\/c1\/questions(\?.*)?$/, { items: [Q(1), Q(2), Q(3, { status: "closed" })], next_cursor: "x" });
  await r("**/api/communities/c1/tags", TAGS);
  await r(/\/api\/communities\/c1\/similar-questions.*/, [Q(9)]);
  await r("**/api/communities/c1/categories", CATS);
  await r("**/api/categories", MANAGED);
  await r(/\/api\/communities\/c1\/topics(\?.*)?$/, { items: [{ id: "t1", author_id: "u2", author_name: "Trần Văn Bình", category_id: "k1", created_at: "2026-03-01T00:00:00Z", last_post_at: "2026-03-01T00:00:00Z", pinned: true, post_count: 3, status: "open", title: "Quy định cộng đồng" }], next_cursor: null });
  const F = (i: number, extra: object = {}) => ({ kind: "question", id: `f${i}`, my_vote: false, first_post_id: null, last_reply: { author_id: "u3", author_name: "Lê Thị Cúc", excerpt: "Trả lời xem trước", created_at: "2026-03-02T00:00:00Z" }, community_id: "c1", community_name: COMMS[0].name, author_id: `u${i}`, author_name: "Trần Văn Bình", title: `Bảng tin số ${i}: phạm vi ISMS`, excerpt: "Trích đoạn có dấu: ệ ữ ặ ằ ẫ", tags: TAGS, score: 2, reply_count: 1, has_accepted_answer: true, closed: false, activity_at: "2026-03-01T00:00:00Z", created_at: "2026-03-01T00:00:00Z", ...extra });
  await r(/\/api\/feed(\?.*)?$/, { items: [F(1), F(2, { kind: "topic", tags: [], excerpt: null, closed: true, has_accepted_answer: false })], next_cursor: "x" });
  await r(/\/api\/feed\/highlights.*/, { stats: { questions: 1204, topics: 87, replies: 5310 }, hot: [{ kind: "question", id: "q1", title: "Thảo luận sôi nổi có tiêu đề khá dài để kiểm tra xuống dòng", reply_count: 5 }], tags: [{ community_id: "c1", slug: "rui-ro", name: "Đánh giá rủi ro", questions: 3 }], contributors: [{ user_id: "u3", display_name: "Lê Thị Cúc", contributions: 12 }] });
  await r("**/api/questions/q1", QV);
  await r("**/api/questions/q1/answers", ANS);
  await r("**/api/questions/q1/my-votes", { question: 0, answers: {} });
  await r(/\/api\/(questions|answers)\/[^/]+\/comments$/, [{ id: "m1", author_id: "u4", author_name: "Phạm Quốc Dũng", body: "Bình luận có dấu: ệ ữ ặ", status: "visible", created_at: "2026-03-02T00:00:00Z" }]);
  await r(/\/api\/watches\/.*/, { level: "regular" });
  await r("**/api/topics/t1", TOPIC);
  await r("**/api/topics/t1/my-state", { bookmarked: false, liked_post_ids: [] });
  await r(/\/api\/topics\/t1\/posts.*/, { items: [POST], next_after: null });
  await r(/\/api\/search.*/, { has_more: false, offset: 0, items: [{ id: "q1", kind: "question", community_id: "c1", question_id: "q1", topic_id: null, post_number: null, rank: 1, title: "Đánh giá rủi ro", title_html: "Đánh giá <mark>rủi ro</mark> tài sản", snippet_html: "…cần <mark>rủi ro</mark>…", created_at: "" }] });
  await r("**/api/communities/c1/moderation-settings", { newcomer_premod_posts: 0, pre_moderation: false });
  await r(/\/api\/communities\/c1\/review-queue.*/, REVIEW);
  await r(/\/api\/communities\/c1\/modlog.*/, { items: [], next_before: null });
}

const PAGES: [string, string, string][] = [
  ["Trang chủ", "/", "Bảng tin số 1: phạm vi ISMS"],
  ["Tất cả cộng đồng", "/groups", "Công ty ABC"],
  ["Ảnh đại diện", "/me/avatar", "sẽ thấy ảnh này cạnh tên bạn"],
  ["Hỏi & Đáp", "/c/c1", "Làm thế nào để đánh giá rủi ro tài sản thông tin số 1?"],
  ["Đặt câu hỏi", "/c/c1/ask", "Đăng câu hỏi"],
  ["Chi tiết câu hỏi", "/q/q1", "Dùng ma trận"],
  ["Diễn đàn", "/c/c1/forum", "Quy định cộng đồng"],
  ["Chủ đề", "/t/t1", "Nên bắt đầu từ danh mục tài sản."],
  ["Tìm kiếm", "/search?q=r%E1%BB%A7i%20ro&c=c1", "tài sản"],
  ["Thông báo", "/notifications", "Lê Thị Cúc"],
  ["Kiểm duyệt", "/c/c1/moderation", "Nội dung đã sửa"],
  ["Quản lý chuyên mục", "/categories", "Thông báo của ban tổ chức"],
];
const VIEWPORTS = [["desktop", { width: 1280, height: 800 }], ["mobile", { width: 375, height: 700 }]] as const;

for (const scheme of ["light", "dark"] as const) {
  for (const [vp, size] of VIEWPORTS) {
    for (const [name, url, expectText] of PAGES) {
      test(`axe: ${name} · ${scheme} · ${vp}`, async ({ page }) => {
        await page.setViewportSize(size);
        await page.emulateMedia({ colorScheme: scheme });
        await mockAll(page);
        await page.goto(url);
        await expect(page.getByText(expectText).first()).toBeVisible();
        await page.waitForLoadState("networkidle");
        await page.mouse.move(0, 0);
        const r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
        expect(r.violations, JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html.slice(0, 160)) })))).toEqual([]);
      });
    }
  }
}

// Giao diện luôn sáng: máy để chế độ tối phải ra cùng màu ở mọi điểm ảnh như chế độ sáng (nền, chữ, logo, ô nhập, thanh cuộn).
for (const [name, url, expectText] of PAGES) {
  test(`luôn sáng: ${name}`, async ({ page }) => {
    await mockAll(page);
    await page.goto(url);
    await expect(page.getByText(expectText).first()).toBeVisible();
    await page.waitForLoadState("networkidle");
    await page.mouse.move(0, 0);
    expect(await schemeDifference(page, true)).toBeLessThanOrEqual(2);
    expect(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toBe("light");
  });
}

test("reflow 320px: không trang nào bị cuộn ngang (WCAG 1.4.10)", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await mockAll(page);
  for (const [name, url, expectText] of PAGES) {
    await page.goto(url);
    await expect(page.getByText(expectText).first()).toBeVisible();
    const over = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    const who = over > 0 ? await page.evaluate(() => [...document.querySelectorAll("body *")].filter((e) => e.getBoundingClientRect().right > document.documentElement.clientWidth + 1).slice(0, 6).map((e) => `${e.tagName}.${String(e.className).slice(0, 50)}→${Math.round(e.getBoundingClientRect().right)}`)) : [];
    expect(over, `${name} tràn ngang ${over}px: ${JSON.stringify(who)}`).toBeLessThanOrEqual(0);
  }
});

// Số đo của LMS ở zoom 100% (chủ dự án gửi): [cỡ màn hình, lề trái, cách mép trên, rộng, cao, bo góc].
const LMS_BAR = [[375, 12, 12, 351, 58, 16], [768, 23.04, 12.29, 721.92, 64, 20], [1024, 30.72, 16.38, 962.56, 64, 20], [1280, 32, 20.48, 1216, 64, 20], [1440, 48, 23.04, 1344, 64, 20], [1920, 288, 24, 1344, 64, 20]] as const;
const bar = (page: Page) => page.locator("header.topbar").evaluate((h) => { const r = h.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height, radius: parseFloat(getComputedStyle(h).borderRadius) }; });

test("thanh trên: cùng kích thước với LMS, một dòng, không tràn ở mọi cỡ màn hình", async ({ page }) => {
  await mockAll(page);
  await page.route("**/api/chat/unread-count", (r) => r.fulfill({ json: { unread_count: 120 } }));
  await page.route("**/api/notifications/unread-count", (r) => r.fulfill({ json: { unread_count: 120 } }));
  await page.route("**/api/me", (r) => r.fulfill({ json: { id: "u1", display_name: "Nguyễn Hoàng Thị Phương Quỳnh Anh", role: "super_admin" } }));
  for (const [width, x, y, w, h, radius] of LMS_BAR) {
    await page.setViewportSize({ width, height: 800 });
    for (const url of ["/", "/c/c1", "/c/c1/chat"]) {
      await page.goto(url);
      await expect(page.getByRole("link", { name: "Thông báo, 120 chưa đọc" })).toBeVisible();
      const at = `${width} ${url}`;
      const b = await bar(page);
      for (const [k, want] of Object.entries({ x, y, w, h, radius })) expect(Math.abs(b[k as keyof typeof b] - want), `${k} ở ${at}: ${JSON.stringify(b)}`).toBeLessThanOrEqual(1);
      // Các khối trên thanh nằm trong thanh và không đè nhau.
      const boxes = await page.locator("header.topbar").evaluate((e) => [...e.children].flatMap((c) => (c.children.length && c.tagName === "DIV" ? [...c.children] : [c])).map((c) => c.getBoundingClientRect()).filter((r) => r.width).map((r) => [r.left, r.right]));
      for (const [i, [l, r]] of boxes.entries()) { expect(l!, at).toBeGreaterThanOrEqual(i ? boxes[i - 1]![1]! - 0.5 : b.x); expect(r!, at).toBeLessThanOrEqual(b.x + b.w); }
      if (url !== "/") expect((await page.locator("#main").boundingBox())!.y, `nội dung bị che ở ${at}`).toBeGreaterThanOrEqual(b.y + b.h);
    }
    const nav = page.getByRole("navigation", { name: "Chính" });
    await expect(nav).toBeVisible({ visible: width >= 1280 });
    await expect(page.getByRole("button", { name: "Cộng đồng" })).toBeVisible({ visible: width < 1280 });
    if (width < 1280) continue;
    await expect(nav.getByText("99+")).toBeVisible();
    const lms = nav.getByRole("link", { name: "Learning Portal" });
    await expect(lms).toHaveAttribute("href", "/auth/lms");
    expect(await nav.evaluate((e) => e.scrollWidth - e.clientWidth), `menu tràn ở ${width}`).toBeLessThanOrEqual(0);
    expect((await lms.evaluate((e) => { const r = document.createRange(); r.selectNodeContents(e); return r.getBoundingClientRect().height; })), `chữ xuống dòng ở ${width}`).toBeLessThan(25);
    await nav.getByRole("link", { name: /Tin nhắn/ }).focus();
    await page.keyboard.press("Tab");
    await expect(lms).toBeFocused();
    expect(await lms.evaluate((e) => { const c = getComputedStyle(e); return `${c.outlineStyle} ${c.outlineWidth}`; })).toBe("solid 2px");
  }
  // Cỡ chữ và hình ở máy tính.
  await page.goto("/");
  const font = (l: Locator) => l.evaluate((e) => { const c = getComputedStyle(e); return `${c.fontSize} ${c.lineHeight} ${c.fontWeight}`; });
  const top = page.locator("header.topbar");
  expect(await font(top.getByText("Learning Community", { exact: true }))).toBe("14px 20px 500");
  const on = top.getByRole("link", { name: "Tổng quan" }).locator("span");
  expect(await font(on)).toBe("13px 19.5px 500");
  expect(await on.evaluate((e) => { const c = getComputedStyle(e, "::after"); return [Math.round(parseFloat(c.width) - e.getBoundingClientRect().width), c.height]; })).toEqual([0, "2px"]);
  const links = await top.getByRole("navigation").evaluate((n) => [...n.children].map((c) => c.getBoundingClientRect()).map((r) => [r.left, r.right]));
  for (let i = 1; i < links.length; i++) expect(links[i]![0]! - links[i - 1]![1]!).toBeCloseTo(24, 0);
  expect((await top.getByAltText("TUV NORD").boundingBox())!.width).toBe(150);
  const search = page.getByLabel("Tìm kiếm (phím tắt: /)");
  expect(await search.boundingBox()).toMatchObject({ width: 190, height: 34 });
  expect(await font(search)).toMatch(/^13px/);
  expect(await font(top.getByText("Nguyễn Hoàng Thị Phương Quỳnh Anh", { exact: true }))).toBe("14px 20px 500");
  expect(await font(top.getByText("Quản trị cấp cao"))).toMatch(/^11px .* 400$/);
  expect(await top.getByRole("button", { name: /Tài khoản của/ }).locator("> :first-child").boundingBox()).toMatchObject({ width: 32, height: 32 });

  await page.setViewportSize({ width: 375, height: 700 });
  await page.getByRole("button", { name: "Cộng đồng" }).click();
  await expect(page.locator("#sidebar").getByRole("link", { name: "Learning Portal" })).toBeVisible();
  const left = (name: string) => page.locator("#sidebar").getByRole("link", { name }).evaluate((e) => { const r = document.createRange(); r.selectNodeContents([...e.childNodes].find((n) => n.nodeType === 3)!); return r.getBoundingClientRect().left; });
  expect(Math.abs(await left("Learning Portal") - await left("Tìm kiếm")), "chữ thẳng hàng với mục có biểu tượng").toBeLessThanOrEqual(1);
});

test("thanh trên thu gọn khi cuộn quá 24px, kể cả khi chỉ một khung cuộn, và mở lại ở đầu trang", async ({ page }) => {
  await mockAll(page);
  await page.route(/\/api\/communities\/c1\/questions(\?.*)?$/, (r) => r.fulfill(ok({ items: Array.from({ length: 20 }, (_, i) => Q(i + 1)), next_cursor: null })));
  for (const [width, url, x] of [[1440, "/", 700], [1440, "/c/c1", 200], [1024, "/c/c1", 200], [375, "/c/c1", 200], [375, "/", 200]] as const) {
    await page.setViewportSize({ width, height: 600 });
    await page.goto(url);
    await expect(page.getByLabel("Tài khoản").first()).toBeVisible();
    await page.waitForLoadState("networkidle");
    const full = await bar(page);
    const main = () => page.locator("#main").evaluate((e) => e.getBoundingClientRect().y + scrollY + e.parentElement!.scrollTop);
    const at = await main();
    await page.mouse.move(x, 450);
    await page.mouse.wheel(0, 20);
    await page.waitForTimeout(350);
    expect(await bar(page), `chưa quá 24px ở ${width} ${url}`).toEqual(full);
    await page.mouse.wheel(0, 200);
    await expect.poll(() => bar(page), { message: `thu gọn ở ${width} ${url}` }).toEqual({ ...full, y: 8, h: 56, radius: 16 });
    expect(Math.abs(await main() - at), `nội dung bị dịch ở ${width} ${url}`).toBeLessThanOrEqual(0.5);
    await page.mouse.wheel(0, -1000);
    await expect.poll(() => bar(page), { message: `mở lại ở ${width} ${url}` }).toEqual(full);
  }
});

test.describe("màn hình cảm ứng", () => {
  test.use({ hasTouch: true, isMobile: true });
  test("vùng bấm trên thanh ≥ 44px, chiều cao thanh không đổi", async ({ page }) => {
    await mockAll(page);
    for (const [width, h] of [[375, 58], [1280, 64]] as const) {
      await page.setViewportSize({ width, height: 800 });
      await page.goto("/");
      await expect(page.getByLabel("Tài khoản").first()).toBeVisible();
      expect((await bar(page)).h).toBe(h);
      const small = await page.locator("header.topbar").evaluate((e) => [...e.querySelectorAll("a, button, input")].map((c) => [c.textContent, c.getBoundingClientRect()] as const).filter(([, r]) => r.width && (r.width < 44 || r.height < 44)).map(([t, r]) => `${t}: ${r.width}x${r.height}`));
      expect(small).toEqual([]);
    }
  });
});

// LMS giả nhớ vị trí cuộn như ScrollRestoration của React Router: sessionStorage, khóa "default" khi tải trang từ ngoài vào.
const LMS_HOME = `<!doctype html><meta name="viewport" content="width=device-width"><div style="height:6000px">Phần đầu</div><script>
history.scrollRestoration = "manual";
const K = "react-router-scroll-positions", saved = JSON.parse(sessionStorage.getItem(K) || "{}");
if (typeof saved.default === "number") scrollTo(0, saved.default);
addEventListener("pagehide", () => sessionStorage.setItem(K, JSON.stringify({ default: scrollY })));
</script>`;
for (const [vp, size] of VIEWPORTS) {
  test(`Learning Portal luôn mở đầu trang chủ LMS (${vp})`, async ({ page, context }) => {
    await page.setViewportSize(size);
    await context.route("https://lms.test/**", (r) => r.fulfill({ contentType: "text/html", body: LMS_HOME }));
    // Playwright không chặn được trang đích của một 303 giả nên chuyển bằng script; 303 thật có test ở API (security_s9).
    await context.route("**/auth/lms", (r) => r.fulfill({ contentType: "text/html", body: '<script>location.replace("https://lms.test/")</script>' }));
    await mockAll(page);
    const y = () => page.evaluate(() => scrollY);
    await page.goto("https://lms.test/");
    await page.evaluate(() => scrollTo(0, 3000));
    // Đối chứng: quay lại LMS trong cùng thẻ thì đúng là bị cuộn về chỗ cũ.
    await page.goto("/");
    await page.goto("https://lms.test/");
    expect(await y()).toBe(3000);

    await page.goto("/");
    if (vp === "mobile") await page.getByRole("button", { name: "Cộng đồng" }).click();
    const [lms] = await Promise.all([context.waitForEvent("page"), page.getByRole("link", { name: "Learning Portal" }).click()]);
    await lms.waitForURL("https://lms.test/");
    expect(await lms.evaluate(() => scrollY)).toBe(0);
    await expect(page).toHaveURL(/127\.0\.0\.1:4173\/$/); // Community vẫn mở ở thẻ cũ
  });
}

test("thanh kính: chữ đạt tương phản AA dù phía sau là ảnh, mảng xanh đậm hay nền đen", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 800 });
  await mockAll(page);
  await page.goto("/");
  const link = page.getByRole("navigation", { name: "Chính" }).getByRole("link", { name: "Cộng đồng" });
  await expect(link).toBeVisible();
  // Trường hợp xấu nhất: sau thanh toàn màu đen.
  await page.evaluate(() => {
    const css = new CSSStyleSheet(); // CSP chặn thẻ <style>, nên gắn qua CSSOM
    css.replaceSync("#main{background:#000!important} #main *{visibility:hidden!important} header *{color:transparent!important}");
    document.adoptedStyleSheets = [css];
  });
  const shot = (await page.screenshot({ clip: (await link.boundingBox())! })).toString("base64");
  const worst = await page.evaluate(async (s) => {
    const lum = (r: number, g: number, b: number) => { const f = (v: number) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
    const img = await createImageBitmap(new Blob([Uint8Array.from(atob(s), (c) => c.charCodeAt(0))]));
    const ctx = new OffscreenCanvas(img.width, img.height).getContext("2d")!;
    ctx.drawImage(img, 0, 0);
    const d = ctx.getImageData(0, 0, img.width, img.height).data;
    let min = 1;
    for (let i = 0; i < d.length; i += 4) min = Math.min(min, lum(d[i]!, d[i + 1]!, d[i + 2]!));
    const muted = lum(0x4b, 0x59, 0x72), primary = lum(0, 0x1f, 0xd2);
    return (min + 0.05) / (Math.max(muted, primary) + 0.05);
  }, shot);
  expect(worst).toBeLessThan(15); // có nền đen thật phía sau, không phải nền trắng
  expect(worst).toBeGreaterThanOrEqual(4.5);
});

test("bàn phím (mobile): mở sidebar bằng nút, vào liên kết, Esc đóng", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 700 });
  await mockAll(page);
  await page.goto("/c/c1");
  await expect(page.locator("#sidebar")).toBeHidden();
  const toggle = page.getByRole("button", { name: "Cộng đồng" });
  await toggle.focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#sidebar")).toBeVisible();
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("Escape");
  await expect(page.locator("#sidebar")).toBeHidden();
});

test("bàn phím (desktop): '/' focus tìm kiếm, Enter tìm trong cộng đồng hiện tại", async ({ page }) => {
  await mockAll(page);
  await page.goto("/c/c1");
  await expect(page.getByRole("heading", { level: 1, name: /Hỏi/ })).toBeVisible();
  await expect(page.getByLabel(/Tìm kiếm/)).toBeVisible(); // ô tìm kiếm chỉ có sau khi /api/me trả về
  await page.keyboard.press("/");
  await expect(page.getByLabel(/Tìm kiếm/)).toBeFocused();
  await page.keyboard.type("rủi ro");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/search\?q=r%E1%BB%A7i%20ro&c=c1$/);
  await expect(page.getByRole("main")).toBeFocused();
});

test("bàn phím: Tab đi qua mọi điều khiển của trang Hỏi & Đáp theo thứ tự hợp lý và luôn thấy focus", async ({ page }) => {
  await mockAll(page);
  await page.goto("/c/c1");
  await expect(page.getByRole("heading", { level: 1, name: /Hỏi/ })).toBeVisible();
  await expect(page.getByRole("button", { name: "Xem thêm" })).toBeVisible();
  const seen: string[] = [];
  for (let i = 0; i < 40; i++) {
    await page.keyboard.press("Tab");
    const d = await page.evaluate(() => {
      const e = document.activeElement as HTMLElement;
      const cs = getComputedStyle(e);
      return { tag: e.tagName, n: (e.getAttribute("aria-label") || e.textContent || e.tagName).trim().slice(0, 40), visibleRing: cs.outlineStyle !== "none" && parseFloat(cs.outlineWidth) >= 2 };
    });
    if (d.tag === "BODY") break;
    expect(d.visibleRing, `Không thấy focus ring ở: ${d.n}`).toBe(true);
    seen.push(d.n);
  }
  expect(seen[0]).toMatch(/Bỏ qua/);
  expect(seen.some((s) => s.includes("Đặt câu hỏi"))).toBe(true);
  expect(seen.some((s) => s.includes("Làm thế nào"))).toBe(true);
  expect(seen.some((s) => s === "Xem thêm")).toBe(true);
});

test("tiếng Việt: dấu hiển thị đúng ở nội dung, tiêu đề, thẻ; không có ô vuông thiếu glyph", async ({ page }) => {
  await mockAll(page);
  await page.goto("/q/q1");
  await expect(page.getByText("ệ ữ ặ ằ ẫ ơ ư đ Đ").first()).toBeVisible();
  // Mọi ký tự tiếng Việt phải có glyph trong font thực tế đang dùng (đo bằng canvas: ký tự thiếu glyph có độ rộng của .notdef).
  const missing = await page.evaluate(() => {
    const c = document.createElement("canvas").getContext("2d")!;
    c.font = getComputedStyle(document.body).font;
    const notdef = c.measureText("\u{10FFFF}").width;
    const txt = "àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđÀÁẠẢÃÂẦẤẬẨẪĂẰẮẶẲẴÈÉẸẺẼÊỀẾỆỂỄÌÍỊỈĨÒÓỌỎÕÔỒỐỘỔỖƠỜỚỢỞỠÙÚỤỦŨƯỪỨỰỬỮỲÝỴỶỸĐ";
    return [...txt].filter((ch) => Math.abs(c.measureText(ch).width - notdef) < 0.01);
  });
  expect(missing).toEqual([]);
  // Dòng cách đủ cho dấu chồng (line-height ≥ 1.5).
  const lh = await page.evaluate(() => { const s = getComputedStyle(document.body); return parseFloat(s.lineHeight) / parseFloat(s.fontSize); });
  expect(lh).toBeGreaterThanOrEqual(1.5);
  await page.screenshot({ path: "test-results/vi-question.png" });
});

test("soạn câu hỏi: nháp sống sót sau khi tải lại trang", async ({ page }) => {
  await mockAll(page);
  await page.goto("/c/c1/ask");
  await page.getByLabel(/^Tiêu đề/).fill("Quy trình đánh giá rủi ro là gì");
  await page.getByLabel(/Nội dung/).fill("Mô tả chi tiết");
  await page.waitForTimeout(800);
  await page.reload();
  await expect(page.getByLabel(/^Tiêu đề/)).toHaveValue("Quy trình đánh giá rủi ro là gì");
  await expect(page.getByLabel(/Nội dung/)).toHaveValue("Mô tả chi tiết");
});

test("hai khung: mở bài giữ nguyên danh sách, bộ lọc và vị trí cuộn; mobile chỉ hiện từng màn", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 560 });
  await mockAll(page);
  await page.route(/\/api\/communities\/c1\/questions(\?.*)?$/, (r) => r.fulfill(ok({ items: Array.from({ length: 12 }, (_, i) => Q(i + 1)), next_cursor: null })));
  const lists: string[] = [];
  page.on("request", (r) => { if (/communities\/c1\/questions/.test(r.url())) lists.push(new URL(r.url()).search); });
  await page.goto("/c/c1?tag=rui-ro");
  const list = page.getByRole("list", { name: "Danh sách câu hỏi" });
  const pane = list.locator("xpath=ancestor::div[1]");
  await expect(list).toBeVisible();
  await pane.evaluate((e) => { e.scrollTop = 60; });
  await list.getByRole("link", { name: /số 1\?/ }).click();
  await expect(page.getByRole("heading", { level: 1, name: /số 1/ })).toBeVisible();
  await expect(list.getByRole("link", { name: /số 1\?/ })).toHaveAttribute("aria-current", "page");
  await expect(page.getByLabel("Lọc theo thẻ")).toHaveValue("rui-ro");
  expect(await pane.evaluate((e) => e.scrollTop)).toBe(60);
  expect(lists).toEqual(["?tag=rui-ro"]);
  // Chỉ từng khung cuộn, cả trang thì không.
  expect(await page.evaluate(() => document.documentElement.scrollHeight - document.documentElement.clientHeight)).toBeLessThanOrEqual(0);
  await page.setViewportSize({ width: 375, height: 700 });
  await expect(list).toBeHidden();
  await page.getByRole("link", { name: "← Danh sách câu hỏi" }).click();
  await expect(list).toBeVisible();
});

test.describe("đo màu nền", () => {
test.use({ bypassCSP: true }); // test tự chèn CSS để ẩn chữ trước khi chụp
test("hero: chữ trắng đạt tương phản AA ở mọi điểm phía sau chữ, kể cả mép cắt chéo", async ({ page }) => {
  for (const size of [{ width: 320, height: 640 }, { width: 1024, height: 768 }, { width: 1440, height: 900 }, { width: 1920, height: 1080 }]) {
    await page.setViewportSize(size);
    await mockAll(page);
    await page.goto("/");
    await expect(page.getByRole("link", { name: "Khám phá cộng đồng" })).toBeVisible();
    // Vùng thật sự có chữ (Range), không phải khung của thẻ; rồi ẩn chữ và đo từng điểm ảnh.
    const clip = await page.evaluate(() => {
      const r = document.createRange();
      const boxes = [...document.querySelectorAll(".hero-panel h1, .hero-panel p")].map((e) => { r.selectNodeContents(e); return r.getBoundingClientRect(); });
      const x = Math.min(...boxes.map((b) => b.left)), y = Math.min(...boxes.map((b) => b.top));
      return { x, y, width: Math.max(...boxes.map((b) => b.right)) - x, height: Math.max(...boxes.map((b) => b.bottom)) - y };
    });
    await page.addStyleTag({ content: ".hero-panel *{color:transparent!important}" });
    const png = (await page.screenshot({ clip })).toString("base64");
    const worst = await page.evaluate(async (b64) => {
      const img = new Image(); img.src = `data:image/png;base64,${b64}`; await img.decode();
      const c = document.createElement("canvas"); c.width = img.width; c.height = img.height;
      const g = c.getContext("2d")!; g.drawImage(img, 0, 0);
      const d = g.getImageData(0, 0, c.width, c.height).data;
      const f = (v: number) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
      let max = 0;
      for (let i = 0; i < d.length; i += 4) max = Math.max(max, 0.2126 * f(d[i]) + 0.7152 * f(d[i + 1]) + 0.0722 * f(d[i + 2]));
      return 1.05 / (max + 0.05);
    }, png);
    expect(worst).toBeGreaterThanOrEqual(4.5);
  }
});
});
