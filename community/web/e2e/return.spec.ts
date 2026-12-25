// "← Danh sách câu hỏi" và "← Diễn đàn": về đúng chỗ như nút Back khi trang trước là danh sách. Dữ liệu giả.
import { expect, test, type Page } from "@playwright/test";

const C = (id: string) => ({ id, kind: "course", slug: id, name: `Khóa ${id}`, role: "member", access: "full", member_count: 12, cover_url: null });
const at = "2026-12-20T00:00:00Z";
const Q = (i: number) => ({ id: `q${i}`, author_id: "u2", author_name: "Trần Văn Bình", title: `Câu hỏi số ${i}`, status: "open", score: 0, answer_count: 0, has_accepted_answer: false, tags: [], created_at: at, last_activity_at: at });
const T = (i: number) => ({ id: `t${i}`, author_id: "u2", author_name: "Trần Văn Bình", category_id: "k1", title: `Chủ đề số ${i}`, status: "open", pinned: false, post_count: 1, created_at: at, last_post_at: at });
const range = (a: number, b: number) => Array.from({ length: b - a + 1 }, (_, i) => a + i);
const errors: string[] = [];
let lists: string[] = [];

test.beforeEach(async ({ page }) => {
  errors.length = 0;
  lists = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => { if (m.type() === "error" && !/404/.test(m.text())) errors.push(m.text()); });
  page.on("request", (r) => { if (/\/communities\/c1\/(questions|topics)/.test(r.url())) lists.push(new URL(r.url()).search); });
  const r = (re: RegExp | string, json: unknown, status = 200) => page.context().route(re, (x) => x.fulfill({ status, json }));
  await r("**/api/**", {}, 404);
  await r("**/api/me", { id: "u1", display_name: "Nguyễn Thị Ánh", role: "learner" });
  await r("**/api/communities", [C("c1"), C("c2")]);
  await r("**/api/unread", []);
  await r("**/api/chat/inbox", []);
  await r(/\/api\/avatars\?/, []);
  await r(/\/api\/communities\/c\d\/tags$/, [{ id: "g1", slug: "the-a", name: "Thẻ A" }]);
  await r(/\/api\/communities\/c\d\/categories$/, [{ id: "k1", name: "Thảo luận chung", parent_id: null, position: 1, posting: "everyone", slug: "chung", can_post: true }]);
  await page.context().route(/\/api\/communities\/c\d\/questions(\?.*)?$/, (x) => {
    const more = /after=|cursor=|before=/.test(x.request().url());
    return x.fulfill({ json: more ? { items: range(21, 41).map(Q), next_cursor: null } : { items: range(1, 20).map(Q), next_cursor: "x" } });
  });
  await r(/\/api\/communities\/c\d\/topics(\?.*)?$/, { items: range(1, 20).map(T), next_cursor: null });
  await page.context().route(/\/api\/questions\/q\d+$/, (x) => {
    const n = Number(/q(\d+)$/.exec(x.request().url())![1]);
    return x.fulfill({ json: { ...Q(n), community_id: "c1", body_html: `<p>Nội dung</p>${"<p>dòng</p>".repeat(40)}<p><a href="/q/q33">Xem thêm ở bài khác</a></p>`, updated_at: at, accepted_answer_id: null } });
  });
  await r(/\/api\/questions\/q\d+\/(answers|comments)$/, []);
  await r(/\/my-votes$/, { question: 0, answers: {} });
  await r(/\/api\/watches\//, { level: "regular" });
  await page.context().route(/\/api\/topics\/t\d+$/, (x) => x.fulfill({ json: { ...T(Number(/t(\d+)$/.exec(x.request().url())![1])), community_id: "c1" } }));
  await r(/\/my-state$/, { bookmarked: false, liked_post_ids: [] });
  await r(/\/api\/topics\/t\d+\/posts/, { items: [{ id: "p1", topic_id: "t1", post_number: 1, reply_to_post_number: null, author_id: "u2", author_name: "Trần Văn Bình", body_html: "<p>Nội dung</p>", status: "visible", like_count: 0, created_at: at, updated_at: at }], next_after: null });
  await r(/\/api\/feed\/highlights/, { stats: { questions: 1, topics: 1, replies: 1 }, hot: [{ kind: "question", id: "q7", title: "Bài đang sôi nổi", reply_count: 5 }], tags: [], contributors: [] });
  await r(/\/api\/feed(\?.*)?$/, { items: [], next_cursor: null });
  await r(/\/api\/notifications(\?.*)?$/, { unread_count: 0, next_before: null, items: [{ id: 1, community_id: "c1", type: "answer", actor_name: "Lê Thị Cúc", title: "Câu hỏi số 9", object_kind: "question", object_id: "q9", read: true, count: 1, created_at: at }] });
});
test.afterEach(() => expect(errors).toEqual([]));

const y = (page: Page) => page.evaluate(() => { const s = document.querySelector("footer[class], [role=contentinfo], footer")!.parentElement!; return Math.round(s.scrollHeight > s.clientHeight + 1 && getComputedStyle(s).overflowY !== "visible" ? s.scrollTop : window.scrollY); });
const scrollTo = async (page: Page, title: string) => {
  const l = page.locator("main").getByRole("link", { name: title, exact: true });
  await expect(l).toBeVisible();
  await page.waitForLoadState("networkidle");
  await l.evaluate((e) => e.scrollIntoView({ block: "center" }));
  await page.waitForTimeout(150);
  return l;
};
const Q_LINK = "← Danh sách câu hỏi", T_LINK = "← Diễn đàn";

const CASES = [
  ["Hỏi & Đáp", "/c/c1", "Câu hỏi số 15", Q_LINK, false],
  ["Hỏi & Đáp, đã bấm Xem thêm", "/c/c1", "Câu hỏi số 38", Q_LINK, true],
  ["Hỏi & Đáp, lọc theo thẻ", "/c/c1?tag=the-a", "Câu hỏi số 15", Q_LINK, false],
  ["Diễn đàn", "/c/c1/forum", "Chủ đề số 15", T_LINK, false],
] as const;

for (const width of [1440, 390]) {
  test.describe(`${width}px`, () => {
    test.use({ viewport: { width, height: 800 } });

    for (const [name, url, title, link, more] of CASES) {
      test(`${name}: liên kết và nút Back về cùng một chỗ`, async ({ page }) => {
        await page.goto(url);
        if (more) await page.getByRole("button", { name: /Xem thêm|Tải thêm/ }).click();
        const row = await scrollTo(page, title);
        const before = await y(page);
        expect(before).toBeGreaterThan(400);
        const asked = lists.length;
        for (const how of ["liên kết", "Back"]) {
          await row.click();
          await expect(page.getByRole("heading", { level: 1, name: title })).toBeVisible();
          expect(await y(page), "bài mở từ đầu trang").toBe(0);
          if (how === "Back") await page.goBack(); else await page.getByRole("link", { name: link }).click();
          await expect(row).toBeVisible();
          await expect(page).toHaveURL(url);
          await expect.poll(async () => Math.abs((await y(page)) - before), { message: how }).toBeLessThanOrEqual(2);
          if (url.includes("tag")) await expect(page.getByLabel("Lọc theo thẻ")).toHaveValue("the-a");
          // Tab đi tiếp từ dòng vừa mở, trang không nhảy.
          await expect(row).toBeFocused();
          await page.keyboard.press("Tab");
          await page.waitForTimeout(100);
          expect(Math.abs((await y(page)) - before), `Tab sau ${how}`).toBeLessThanOrEqual(150);
          await page.evaluate(() => (document.activeElement as HTMLElement).blur());
          await row.evaluate((e) => e.scrollIntoView({ block: "center" }));
          await page.waitForTimeout(150);
        }
        expect(lists.length, "không tải lại danh sách").toBe(asked);
      });
    }

    test("mở bài từ nơi khác: liên kết mở danh sách ở đầu trang, không lùi lịch sử", async ({ page }) => {
      const top = async () => { await expect(page).toHaveURL("/c/c1"); await expect(page.locator("main").getByRole("link", { name: "Câu hỏi số 1", exact: true })).toBeVisible(); expect(await y(page)).toBe(0); };
      // Tổng quan
      await page.goto("/");
      await page.getByRole("link", { name: /Bài đang sôi nổi/ }).click();
      await page.getByRole("link", { name: Q_LINK }).click();
      await top();
      // Thông báo, sau khi vừa xem danh sách của cộng đồng này
      await page.goto("/c/c1");
      await page.getByRole("link", { name: "Thông báo" }).click();
      await page.getByRole("link", { name: /Câu hỏi số 9/ }).click();
      await page.getByRole("link", { name: Q_LINK }).click();
      await top();
      // Danh sách của cộng đồng khác
      await page.goto("/c/c2");
      await page.getByRole("link", { name: /Bài đang sôi nổi/ }).click();
      await page.getByRole("link", { name: Q_LINK }).click();
      await top();
      // Dán địa chỉ vào thẻ mới
      const tab = await page.context().newPage();
      await tab.goto("/q/q3");
      await tab.getByRole("link", { name: Q_LINK }).click();
      await expect(tab).toHaveURL("/c/c1");
      await expect(tab.locator("main").getByRole("link", { name: "Câu hỏi số 1", exact: true })).toBeVisible();
    });

    test("danh sách → bài A → bài B: về danh sách, không về bài A", async ({ page }) => {
      await page.goto("/c/c1");
      await (await scrollTo(page, "Câu hỏi số 15")).click();
      await page.getByRole("link", { name: "Xem thêm ở bài khác" }).click();
      await expect(page.getByRole("heading", { level: 1, name: "Câu hỏi số 33" })).toBeVisible();
      await page.getByRole("link", { name: Q_LINK }).click();
      await expect(page).toHaveURL("/c/c1");
      await expect(page.locator("main").getByRole("link", { name: "Câu hỏi số 1", exact: true })).toBeVisible();
    });

    test("tải lại trang bài rồi bấm liên kết: vẫn còn bộ lọc", async ({ page }) => {
      await page.goto("/c/c1?tag=the-a");
      await (await scrollTo(page, "Câu hỏi số 15")).click();
      await expect(page.getByRole("heading", { level: 1, name: "Câu hỏi số 15" })).toBeVisible();
      await page.reload();
      await page.getByRole("link", { name: Q_LINK }).click();
      await expect(page).toHaveURL("/c/c1?tag=the-a");
    });

    test("Ctrl + bấm và chuột giữa: mở thẻ mới, thẻ cũ giữ nguyên", async ({ page, context }) => {
      await page.goto("/c/c1");
      await (await scrollTo(page, "Câu hỏi số 15")).click();
      const link = page.getByRole("link", { name: Q_LINK });
      await expect(link).toHaveAttribute("href", "/c/c1");
      for (const opts of [{ modifiers: ["ControlOrMeta"] }, { button: "middle" }] as const) {
        const [tab] = await Promise.all([context.waitForEvent("page"), link.click(opts as Parameters<typeof link.click>[0])]);
        await expect(tab).toHaveURL(/\/c\/c1$/);
        await expect(page).toHaveURL(/\/q\/q15$/);
        await tab.close();
      }
    });
  });
}
