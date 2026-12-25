// Bố cục theo góp ý 25/12/2026: menu trên, trang tổng quan, trang trong một cộng đồng. Dữ liệu giả.
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

const LONG = "E4.021 – YÊU CẦU CHƯƠNG TRÌNH VERIFIED CARBON STANDARD (VCS) VERSION 5.0: TIÊU CHÍ ĐỦ ĐIỀU KIỆN, RANH GIỚI DỰ ÁN VÀ PHƯƠNG PHÁP LUẬN ÁP DỤNG";
const WIDTHS = [320, 390, 768, 1024, 1440, 1920];
const C = (i: number, name = `Khóa số ${i}`, role = "member") => ({ id: `c${i}`, kind: i ? "course" : "global", slug: `s${i}`, name, role, access: "full", member_count: 12, cover_url: null });
const row = (id: string, community_id: string, title: string, unread: number) => ({ id, community_id, channel_id: "k1", channel_name: "Chung", title, unread, last_author: "Trần Văn Bình", last_excerpt: "Mai lớp mình bắt đầu lúc 8 giờ, các bạn nhớ mang theo tài liệu chương 3 nhé", last_message_at: "2026-12-25T06:00:00Z" });
const INBOX = [row("t1", "c3", "Lịch học tuần này", 5), row("t2", "c1", LONG.slice(0, 118), 120), row("t3", "c0", "Giới thiệu bản thân", 0)];
const many = [C(0, "Cộng đồng chung"), C(1, LONG), ...Array.from({ length: 23 }, (_, i) => C(i + 2))];

async function mock(page: Page, communities: unknown[] = many, unread: unknown[] = [{ community_id: "c1", notifications: 2, messages: 0 }, { community_id: "c3", notifications: 0, messages: 5 }]) {
  const r = (re: RegExp | string, json: unknown, status = 200) => page.route(re, (x) => x.fulfill({ status, json }));
  await r("**/api/**", {}, 404);
  await r("**/api/me", { id: "u1", display_name: "Nguyễn Thị Ánh", role: "learner" });
  await r("**/api/communities", communities);
  await r("**/api/unread", unread);
  await r(/\/api\/avatars\?/, []);
  await r(/\/tags$/, []);
  await r(/\/questions(\?.*)?$/, { items: [], next_cursor: null });
  await r(/\/topics(\?.*)?$/, { items: [], next_cursor: null });
  await r(/\/api\/feed\/highlights/, { stats: { questions: 1, topics: 1, replies: 1 }, hot: [{ kind: "question", id: "q1", title: "Bạn thấy cộng đồng này như thế nào?", reply_count: 5 }], tags: [], contributors: [] });
  await r(/\/api\/feed(\?.*)?$/, { items: [], next_cursor: null });
  await r(/\/channels$/, [{ id: "k1", community_id: "c1", slug: "chung", name: "Chung", is_private: false, archived: false, muted: false, unread: 0 }]);
  await r(/\/api\/chat\/channels\/k1\/topics/, { items: [{ id: "t1", channel_id: "k1", title: "Lịch học", unread: 0, message_count: 1, author_id: "u2", author_name: "Bình", last_message_id: 1, last_read_message_id: 1, last_activity_at: "2026-12-25T00:00:00Z", created_at: "2026-12-25T00:00:00Z", locked: false }], next_cursor: null });
  await r("**/api/chat/inbox", INBOX);
  await r(/\/api\/chat\/topics\/t1\/messages/, { items: [], next_cursor: null });
}
const overflow = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
const box = async (l: import("@playwright/test").Locator) => (await l.boundingBox())!;
const mine = (page: Page) => page.getByRole("navigation", { name: "Cộng đồng của tôi" });

for (const width of WIDTHS) {
  test(`${width}px: không tràn ngang, footer cuối vùng cuộn, tên khóa rất dài và 25 cộng đồng`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await mock(page);
    for (const path of ["/", "/groups", "/c/c1", "/c/c1/forum", "/c/c1/moderation"]) {
      await page.goto(path);
      await expect(page.locator("main h1").first()).toBeVisible();
      await expect(page.locator("main").getByRole("link", { name: new RegExp(LONG.slice(0, 20)) }).or(page.getByText(LONG)).filter({ visible: true }).first()).toBeVisible();
      expect(await overflow(page), `${path} tràn ngang`).toBeLessThanOrEqual(0);
      const footer = page.getByRole("contentinfo");
      expect(await footer.evaluate((f) => { const s = f.parentElement!; s.scrollTop = 1e6; window.scrollTo(0, 1e6); return Math.round(f.getBoundingClientRect().bottom - window.innerHeight); }), `${path}: footer ở cuối`).toBeLessThanOrEqual(1);
    }
  });
}

test("trong một cộng đồng: cột trái là cộng đồng của tôi, thanh trên thẳng cột, người thường không thấy Kiểm duyệt", async ({ page }) => {
  await mock(page);
  for (const width of [1024, 1440, 1920]) {
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/c/c1");
    const list = mine(page);
    await expect(list.getByRole("link")).toHaveCount(25);
    const cur = list.locator("[aria-current]");
    await expect(cur).toHaveCount(1);
    await expect(cur).toHaveClass(/bg-tint.*font-bold/);
    await expect(cur).toHaveAccessibleName(`${LONG} , có thông báo mới`);
    await expect(list.getByRole("link", { name: /Khóa số 3.*có tin nhắn mới/ })).toHaveClass(/font-bold/);
    await expect(list.getByRole("link", { name: "Khóa số 4", exact: true })).toHaveClass(/font-medium/);
    // Nhãn ở thanh trên rộng đúng bằng cột trái.
    const pane = await box(page.locator("main [data-pane]"));
    const label = await page.getByRole("link", { name: "Cộng đồng của tôi", exact: true }).evaluate((e) => { const b = e.parentElement!.getBoundingClientRect(); return { x: b.x, width: b.width }; });
    expect([label.x, label.width]).toEqual([pane.x, pane.width]);
    // Thanh phải: tên khóa rồi đúng ba khu vực của người thường, nằm bên phải cột trái.
    const areas = page.getByRole("navigation", { name: "Khu vực cộng đồng" });
    expect(await areas.getByRole("link").allTextContents()).toEqual(["Hỏi & Đáp", "Diễn đàn", "Trò chuyện"]);
    expect((await box(page.locator("p[title]"))).x).toBeGreaterThanOrEqual(pane.x + pane.width);
    expect((await box(page.getByRole("heading", { level: 1, name: "Hỏi & Đáp" }))).x).toBeGreaterThan(pane.x + pane.width);
    await expect(page.locator("main").getByRole("link", { name: "Đặt câu hỏi" }).last()).toBeVisible();
  }
  // Cộng đồng ở cuối danh sách dài: dòng đang mở tự vào tầm nhìn.
  await page.setViewportSize({ width: 1440, height: 700 });
  await page.goto("/c/c24");
  await expect(mine(page).locator("[aria-current]")).toBeInViewport();
});

test("quản trị viên của cộng đồng thấy Kiểm duyệt", async ({ page }) => {
  await mock(page, [C(1, "Khóa A", "moderator")]);
  await page.route(/moderation-settings/, (x) => x.fulfill({ json: {} }));
  await page.goto("/c/c1");
  await expect(page.getByRole("navigation", { name: "Khu vực cộng đồng" }).getByRole("link", { name: "Kiểm duyệt" })).toBeVisible();
});

test("tổng quan 1440×900: hàng cộng đồng và đầu khối chung nằm trong màn hình; không còn hồ sơ và nút Khám phá", async ({ page }) => {
  await mock(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");
  await expect(page.locator("#my-row img").first()).toBeInViewport({ ratio: 1 });
  await expect(page.locator("#my-row li").first()).toBeInViewport({ ratio: 1 });
  await expect(page.getByText("Bạn muốn hỏi hay chia sẻ điều gì?")).toBeInViewport({ ratio: 1 });
  await expect(page.getByRole("heading", { name: "Đang sôi nổi" })).toBeInViewport({ ratio: 1 });
  await expect(page.getByText("Khám phá cộng đồng")).toHaveCount(0);
  await expect(page.locator("main").getByText("Nguyễn Thị Ánh")).toHaveCount(0);
  await page.getByRole("link", { name: "Xem tất cả" }).click();
  await expect(page).toHaveURL(/\/groups$/);
  await expect(mine(page)).toBeVisible();
  await expect(mine(page).locator("[aria-current]")).toHaveCount(0);
  await expect(page.getByRole("navigation", { name: "Khu vực cộng đồng" })).toHaveCount(0);
  await page.setViewportSize({ width: 1920, height: 1000 });
  await page.goto("/");
  await expect(page.locator("#my-row")).toBeVisible();
  expect(Math.abs((await box(page.locator(".hero"))).height - 335)).toBeLessThanOrEqual(3);
});

test("ảnh đầu trang không cắt đầu nhân vật ở mọi cỡ màn hình", async ({ page }) => {
  await mock(page);
  for (const width of [...WIDTHS, 640, 1279, 1280, 1536, 2560]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/");
    // Trong ảnh gốc 1671×941, đầu người cao nhất bắt đầu ở khoảng 11% chiều cao: phần bị cắt phía trên phải ít hơn thế.
    const cut = await page.locator(".hero-photo").evaluate((i: HTMLImageElement) => {
      const b = i.getBoundingClientRect(), h = (b.width * 941) / 1671, y = parseFloat(getComputedStyle(i).objectPosition.split(" ")[1]!) / 100;
      return { top: h > b.height ? ((h - b.height) * y) / h : 0, side: h < b.height ? 1 - (b.width * 941) / 1671 / b.height : 0 };
    });
    expect(cut.top, `cắt phía trên ở ${width}`).toBeLessThan(0.08);
    expect(cut.side, `cắt hai bên ở ${width}`).toBeLessThan(0.1);
  }
});

test("hàng thẻ: nút trước/sau, bàn phím, vuốt; tắt nút khi tới đầu", async ({ page }) => {
  await mock(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");
  const row = page.locator("#my-row"), left = () => row.evaluate((e) => e.scrollLeft);
  const back = page.getByRole("button", { name: "Các cộng đồng trước" }), next = page.getByRole("button", { name: "Các cộng đồng sau" });
  await expect(back).toHaveAttribute("aria-disabled", "true");
  await next.focus();
  await page.keyboard.press("Enter");
  await expect.poll(left).toBeGreaterThan(500);
  await expect(back).toHaveAttribute("aria-disabled", "false");
  await back.click();
  await expect.poll(left).toBeLessThanOrEqual(2);
  for (let i = 0; i < 9; i++) await page.keyboard.press("Tab"); // Tab từ nút "trước" qua "sau" rồi từng thẻ
  const focused = row.locator("li", { has: page.locator(":focus") });
  await expect(focused).toHaveCount(1);
  await expect(focused).toBeInViewport({ ratio: 0.9 });
  const w = (await box(row.locator("li").first())).width;
  expect(w).toBeGreaterThanOrEqual(240);
  expect(w).toBeLessThanOrEqual(260);
  await expect(row.locator("li").nth(1).locator("h3")).toHaveClass(/font-bold/);
  await expect(row.locator("li").nth(1)).toContainText("có thông báo mới");
  expect(await row.evaluate((e) => getComputedStyle(e).overflowX)).toBe("auto"); // vuốt được trên điện thoại
});

test("dưới 1024px: cột trái là ngăn mở từ nút 'Cộng đồng của tôi'", async ({ page }) => {
  await mock(page);
  for (const width of [390, 768, 1023]) {
    await page.setViewportSize({ width, height: 800 });
    await page.goto("/c/c1");
    await expect(mine(page)).toBeHidden();
    await page.getByRole("button", { name: /^Cộng đồng của tôi/ }).click();
    await expect(mine(page).filter({ visible: true }).getByRole("link")).toHaveCount(25);
    await mine(page).filter({ visible: true }).getByRole("link", { name: "Khóa số 5", exact: true }).click();
    await expect(page).toHaveURL(/\/c\/c5$/);
    await expect(page.locator("#my-sheet")).toHaveCount(0);
  }
});

test("phong thư: danh sách tin chưa đọc nằm gọn trong màn hình, bấm vào thì tới cuộc trò chuyện", async ({ page }) => {
  await mock(page);
  for (const [width, height] of [[320, 568], [390, 800], [768, 800], [1440, 900]] as const) {
    await page.setViewportSize({ width, height });
    for (const path of ["/", "/c/c1/chat"]) {
      await page.goto(path);
      await page.getByRole("button", { name: "Tin nhắn, 5 chưa đọc" }).click();
      const menu = page.getByRole("region", { name: "Tin nhắn mới" });
      await expect(menu.getByRole("list", { name: "Chưa đọc" }).getByRole("link")).toHaveCount(2);
      await expect(menu.getByText("99+")).toBeVisible();
      const b = await box(menu);
      expect(b.x, `${width} ${path}`).toBeGreaterThanOrEqual(0);
      expect(b.x + b.width, `${width} ${path}`).toBeLessThanOrEqual(width);
      expect(b.y + b.height, `${width} ${path}`).toBeLessThanOrEqual(height);
      expect(await menu.evaluate((e) => e.scrollWidth - e.clientWidth), `tràn ngang ở ${width}`).toBeLessThanOrEqual(0);
      expect(await overflow(page)).toBeLessThanOrEqual(0);
      expect((await new AxeBuilder({ page }).include("#mail-menu").analyze()).violations.map((v) => [v.id, v.nodes.map((n) => n.html)])).toEqual([]);
    }
    await page.getByRole("link", { name: /Lịch học tuần này/ }).click();
    await expect(page).toHaveURL(/\/c\/c3\/chat\/k1\/t1$/);
    await expect(page.locator("#mail-menu")).toHaveCount(0);
  }
  // Menu ở màn hình nhỏ dẫn tới trang có cùng danh sách.
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto("/");
  await page.getByRole("button", { name: "Menu" }).click();
  await page.locator("#sidebar").getByRole("link", { name: /Tin nhắn/ }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Tin nhắn" })).toBeVisible();
  await expect(page.locator("main").getByRole("link", { name: /Lịch học tuần này/ })).toBeVisible();
});

test("axe: trang cộng đồng, hai ngăn trượt và menu tài khoản", async ({ page }) => {
  await mock(page);
  const check = async (at: string) => expect((await new AxeBuilder({ page }).analyze()).violations.map((v) => [v.id, v.nodes.map((n) => n.html)]), at).toEqual([]);
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/c/c1");
    await expect(page.getByRole("heading", { level: 1, name: "Hỏi & Đáp" })).toBeVisible();
    await check(`trang cộng đồng ${width}`);
    await page.getByRole("button", { name: /Tài khoản của/ }).click();
    await check(`menu tài khoản ${width}`);
    await page.keyboard.press("Escape");
    if (width > 1000) continue;
    await page.getByRole("button", { name: /^Cộng đồng của tôi/ }).click();
    await check("ngăn cộng đồng");
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Menu" }).click();
    await check("ngăn menu");
  }
});

test("chưa tham gia cộng đồng nào: tổng quan và /groups vẫn dùng được", async ({ page }) => {
  await mock(page, [], []);
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/");
    await expect(page.locator("main").getByText(/chưa (tham gia|có)/i).first()).toBeVisible();
    expect(await overflow(page)).toBeLessThanOrEqual(0);
    await page.goto("/groups");
    await expect(page.locator("main").getByText(/chưa tham gia/i).filter({ visible: true }).first()).toBeVisible();
    expect(await overflow(page)).toBeLessThanOrEqual(0);
  }
});

test("trò chuyện: ô nhập nằm trọn trong màn hình ở mọi cỡ; vẫn đổi được cộng đồng", async ({ page }) => {
  await mock(page);
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/c/c1/chat/k1/t1");
    await expect(page.locator("main textarea").first()).toBeInViewport({ ratio: 1 });
    expect(await overflow(page), `tràn ở ${width}`).toBeLessThanOrEqual(0);
  }
  await page.getByRole("button", { name: /^Cộng đồng của tôi/ }).click();
  await expect(mine(page).locator("[aria-current]")).toHaveAccessibleName(/^E4\.021/);
});
