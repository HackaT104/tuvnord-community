import { expect, test, type Page } from "@playwright/test";

// Khóa A có ảnh bìa 1600×900 ở LMS giả, có chữ ở bốn góc; khóa B không có (stack.sh). API chép ảnh lúc khởi động.
const A = "00000000-0000-7000-8000-00000000ca01";
/** Lưới thẻ ở /groups (cột trái cũng có ảnh nhỏ của cùng các cộng đồng). */
const GRID = "main section li img";
const real = /^\/api\/covers\/[0-9a-f]{64}$/;

/** Mọi ảnh bìa đang hiện trong `sel`: đã tải, đúng 16:9, không cắt, không méo. */
async function covers(page: Page, sel: string) {
  return page.locator(sel).evaluateAll((els) => (els as HTMLImageElement[]).filter((e) => e.checkVisibility()).map((e) => {
    const b = e.getBoundingClientRect();
    return { src: e.getAttribute("src")!, w: e.naturalWidth, h: e.naturalHeight, ratio: b.width / b.height, fit: getComputedStyle(e).objectFit };
  }));
}

for (const width of [1440, 390]) {
  test(`ảnh bìa khóa học hiện trọn vẹn ở ${width}px`, async ({ browser }) => {
    const ctx = await browser.newContext({ baseURL: "http://127.0.0.1:4174", viewport: { width, height: 900 }, extraHTTPHeaders: { cookie: "__Host-community_session=e2etoken9" } });
    const bad: string[] = [];
    await ctx.exposeBinding("report", (_, v: string) => { bad.push(v); });
    await ctx.addInitScript(() => document.addEventListener("securitypolicyviolation", (e) => (window as unknown as { report(v: string): void }).report(`${e.violatedDirective} ${e.blockedURI}`)));
    const page = await ctx.newPage();
    for (const [url, sel] of [["/groups", GRID], [`/c/${A}`, "main section img[src^='/api/covers/']"]] as const) {
      await page.goto(url);
      await expect(page.locator(sel).first()).toBeVisible();
      await expect.poll(async () => (await covers(page, sel)).every((c) => c.w > 0)).toBe(true);
      const list = await covers(page, sel);
      const mine = list.filter((c) => real.test(c.src));
      expect(mine).toHaveLength(1);
      expect(mine[0]).toMatchObject({ w: 1600, h: 900, fit: "contain" });
      for (const c of list) expect(Math.abs(c.ratio - 16 / 9)).toBeLessThan(0.02);
      if (url === "/groups") expect(list.length).toBeGreaterThan(1); // khóa B và cộng đồng chung dùng ảnh minh họa
      expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
    }
    expect(bad).toEqual([]);
    await ctx.close();
  });
}

test("ảnh không tải được thì hiện ảnh minh họa, không để ô trống", async ({ browser }) => {
  const ctx = await browser.newContext({ baseURL: "http://127.0.0.1:4174", extraHTTPHeaders: { cookie: "__Host-community_session=e2etoken9" } });
  const page = await ctx.newPage();
  await page.route("**/api/covers/*", (r) => r.fulfill({ status: 503, body: "" }));
  await page.goto("/groups");
  await expect(page.locator(GRID).first()).toBeVisible();
  await expect.poll(async () => (await covers(page, GRID)).every((c) => c.w > 0 && !real.test(c.src))).toBe(true);
  await ctx.close();
});
