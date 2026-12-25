import { expect, test, type Page } from "@playwright/test";

const COMMS = ["c1", "c2", "c3", "c4", "c5"].map((id, i) => ({ id, kind: "course", slug: id, name: `Khóa ISO 9001 số ${i + 1}`, role: "member", access: "full", member_count: 12, cover_url: null }));
const Q = (i: number) => ({ id: `q${i}`, author_id: "u2", author_name: "Trần Văn Bình", title: `Câu hỏi số ${i}`, status: "open", score: i, answer_count: 0, has_accepted_answer: false, tags: [], created_at: "2026-03-01T00:00:00Z", last_activity_at: "2026-03-01T00:00:00Z", my_vote: false });
const SCROLLER = "div:has(> #main)";

async function mock(page: Page, authed = true) {
  const r = (re: RegExp | string, json: unknown, status = 200) => page.route(re, (x) => x.fulfill({ status, json }));
  await r("**/api/**", {}, 404);
  await r("**/api/me", authed ? { id: "u1", display_name: "Nguyễn Thị Ánh", role: "learner" } : {}, authed ? 200 : 401);
  await r("**/api/communities", COMMS);
  await r(/\/api\/avatars\?/, []);
  await r("**/api/unread", []);
  await r(/\/api\/feed\/highlights/, { stats: { questions: 1, topics: 2, replies: 3 }, hot: [], tags: [], contributors: [] });
  await r(/\/api\/feed(\?.*)?$/, { items: [], next_cursor: null });
  await r(/\/api\/notifications(\?.*)?$/, { items: [], next_before: null, unread_count: 0 });
  await r(/\/api\/communities\/c1\/questions/, { items: Array.from({ length: 30 }, (_, i) => Q(i + 1)), next_cursor: null });
  await r(/\/api\/communities\/c1\/tags/, []);
  await r("**/api/questions/q1", { ...Q(1), community_id: "c1", body_html: "<p>Nội dung dài.</p>".repeat(60), updated_at: "2026-03-01T00:00:00Z", accepted_answer_id: null });
  await r("**/api/questions/q1/answers*", []);
  await r(/\/api\/communities\/c1\/channels/, []);
}
const box = (page: Page) => page.locator("footer").evaluate((e) => { const r = e.getBoundingClientRect(); return { x: r.x, top: r.top, bottom: r.bottom, w: r.width, h: r.height }; });
/** Cuộn hết trang bằng con lăn, như người dùng, khi con trỏ ở cột nội dung. */
async function toEnd(page: Page) {
  const { width, height } = page.viewportSize()!;
  await page.mouse.move(width * 0.7, height * 0.6);
  await expect.poll(async () => { await page.mouse.wheel(0, 3000); return Math.round((await box(page)).bottom); }).toBeLessThanOrEqual(height + 1);
}
const overflow = (page: Page) => page.evaluate((s) => Math.max(...[document.documentElement, document.querySelector(s)!].map((e) => e.scrollWidth - e.clientWidth)), SCROLLER);

const URLS = ["/", "/groups", "/c/c1", "/q/q1", "/search", "/notifications", "/khong-co"];

for (const width of [1440, 1024, 768, 390, 320]) {
  test(`chân trang ở ${width}px: cuối mọi trang, không dính đáy, hiện đủ khi cuộn hết`, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.setViewportSize({ width, height: 700 });
    await mock(page);
    for (const url of URLS) {
      await page.goto(url);
      await expect(page.locator("footer")).toHaveCount(1);
      await page.waitForLoadState("networkidle");
      const before = await box(page);
      const main = await page.locator("#main").evaluate((e) => e.getBoundingClientRect().bottom);
      expect(before.top, `${url}: đè lên nội dung`).toBeGreaterThanOrEqual(main - 0.5);
      if (["/", "/groups", "/c/c1", "/q/q1"].includes(url)) expect(before.top, `${url}: chưa cuộn mà đã thấy`).toBeGreaterThanOrEqual(700 - 1);
      await toEnd(page);
      const at = await box(page);
      expect(Math.abs(at.bottom - 700), `${url}: sát đáy`).toBeLessThanOrEqual(1.5);
      expect([at.x, Math.round(at.w)], url).toEqual([0, width]);
      if (width === 1440) expect(Math.abs(at.h - 354)).toBeLessThanOrEqual(1);
      if (width === 390) expect(Math.abs(at.h - 510)).toBeLessThanOrEqual(1);
      await expect(page.locator("footer .reveal:not(.is-visible)")).toHaveCount(0);
      await expect.poll(() => page.locator("footer .reveal").evaluateAll((e) => e.every((x) => getComputedStyle(x).opacity === "1"))).toBe(true);
      expect(await overflow(page), `${url}: cuộn ngang`).toBeLessThanOrEqual(0);
      // Email và mũi tên nằm trong cột.
      const [col, mail, arrow] = await page.evaluate(() => [".site-footer__contact", ".site-footer__email-text > span", ".site-footer__email svg"].map((s) => document.querySelector(s)!.getBoundingClientRect().right));
      expect(mail!, url).toBeLessThanOrEqual(col! + 0.5);
      expect(arrow!, url).toBeLessThanOrEqual(col! + 0.5);
    }
    expect(errors).toEqual([]);
  });
}

test("trang chat và Tin nhắn không có chân trang", async ({ page }) => {
  await mock(page);
  await page.goto("/c/c1/chat");
  await expect(page.getByRole("heading", { name: "Kênh" })).toBeVisible();
  await expect(page.locator("footer")).toHaveCount(0);
  await page.route("**/api/communities", (r) => r.fulfill({ json: [] }));
  await page.goto("/messages");
  await expect(page.getByText(/chưa có phòng trò chuyện/)).toBeVisible();
  await expect(page.locator("footer")).toHaveCount(0);
});

test("chưa đăng nhập: liên kết thứ tư là Đăng nhập; Tab đi hết và viền chọn thấy rõ", async ({ page }) => {
  await mock(page, false);
  await page.goto("/");
  const links = page.getByRole("contentinfo").getByRole("link");
  await expect(links).toHaveCount(5);
  expect(await links.evaluateAll((e) => e.map((a) => [a.getAttribute("href"), a.getAttribute("target")]))).toEqual([
    ["https://lms.tuvnordvn.com/courses", null], ["https://lms.tuvnordvn.com/library", null], ["https://lms.tuvnordvn.com/about", null], ["/auth/login", null], ["mailto:supportelearning@tuvnord.vn", null]]);
  await links.first().focus();
  for (let i = 0; i < 5; i++) {
    await expect(links.nth(i)).toBeFocused();
    await expect(links.nth(i)).toBeInViewport();
    expect(await links.nth(i).evaluate((e) => { const c = getComputedStyle(e); return `${c.outlineStyle} ${c.outlineWidth} ${c.outlineColor}`; })).toBe("solid 2px rgb(255, 255, 255)");
    await page.keyboard.press("Tab");
  }
});

test("màn hình rất cao: trang ngắn vẫn sát đáy và hiện đủ chân trang", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 2600 });
  await mock(page);
  await page.goto("/groups");
  await expect.poll(async () => (await box(page)).bottom).toBe(2600);
  await expect(page.locator("footer .reveal:not(.is-visible)")).toHaveCount(0);
});

test("giảm chuyển động: hiện ngay khi chưa cuộn tới", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 390, height: 700 });
  await mock(page);
  await page.goto("/groups");
  await expect(page.locator("footer")).toHaveCount(1);
  expect(await page.locator("footer .reveal").evaluateAll((e) => e.every((x) => { const c = getComputedStyle(x); return c.opacity === "1" && c.transform === "none" && c.filter === "none"; }))).toBe(true);
});

test("danh sách bên trái đứng yên khi cuộn bài dài, chỉ nhường chỗ cho chân trang ở cuối", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 700 });
  await mock(page);
  await page.goto("/q/q1");
  const list = page.getByRole("navigation", { name: "Cộng đồng của tôi" }).getByRole("link", { name: "Khóa ISO 9001 số 2" });
  await expect(list).toBeVisible();
  const y = async () => (await list.boundingBox())!.y;
  const start = await y();
  await page.mouse.move(1000, 450);
  await page.mouse.wheel(0, 600);
  await expect.poll(() => page.locator(SCROLLER).evaluate((e) => e.scrollTop)).toBe(600);
  expect(Math.abs((await y()) - start)).toBeLessThanOrEqual(1);
});
