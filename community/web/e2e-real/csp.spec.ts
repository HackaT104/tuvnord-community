import { expect, test } from "@playwright/test";

// Giao diện chạy được dưới đúng CSP dự kiến ở Caddy: duyệt các trang chính, mở menu, soạn bài và chat; không có vi phạm nào.
const A = "00000000-0000-7000-8000-00000000ca01";
test("không có vi phạm CSP trên các trang chính", async ({ browser }) => {
  const ctx = await browser.newContext({ baseURL: "http://127.0.0.1:4174", extraHTTPHeaders: { cookie: "__Host-community_session=e2etoken2" } });
  const seen: string[] = [];
  await ctx.exposeBinding("report", (_, v: string) => { seen.push(v); });
  await ctx.addInitScript(() => document.addEventListener("securitypolicyviolation", (e) => (window as unknown as { report(v: string): void }).report(`${e.violatedDirective} ${e.blockedURI} ${e.sourceFile}`)));
  const page = await ctx.newPage();
  const res = await page.goto("/");
  expect(res!.headers()["content-security-policy"]).toContain("script-src 'self'");
  for (const u of [`/c/${A}`, `/c/${A}/ask`, `/c/${A}/forum`, `/c/${A}/moderation`, "/notifications", "/search?q=iso", `/c/${A}/chat/00000000-0000-7000-8000-00000000cc02/00000000-0000-7000-8000-00000000dd01`]) {
    await page.goto(u);
    await expect(page.getByRole("heading").first()).toBeVisible();
    await expect(page.getByRole("contentinfo")).toHaveCount(u.includes("/chat/") ? 0 : 1);
  }
  await expect(page.getByLabel("Soạn tin nhắn")).toBeEnabled(); // WebSocket cùng origin
  await page.getByLabel("Soạn tin nhắn").fill("thử");
  // Đối chứng: bộ bắt vi phạm có hoạt động.
  expect(seen).toEqual([]);
  await page.evaluate(() => { const s = document.createElement("script"); s.textContent = "window.hacked = 1"; document.body.append(s); });
  await expect.poll(() => seen.length).toBeGreaterThan(0);
  expect(await page.evaluate(() => (window as unknown as { hacked?: number }).hacked)).toBeUndefined();
  await ctx.close();
});
