import { execFileSync, spawn } from "node:child_process";
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Browser, type Page } from "@playwright/test";

// Đính kèm THẬT: trình duyệt → API → đĩa → trình duyệt người khác. Tệp giả tạo tại chỗ.
const A = "00000000-0000-7000-8000-00000000ca01";
const TOPIC = `/c/${A}/chat/00000000-0000-7000-8000-00000000cc02/00000000-0000-7000-8000-00000000dd03`;
const sql = (q: string) => execFileSync("psql", ["-qAt", "-U", "postgres", "-d", "e2e_real", "-c", q], { env: { PGHOST: "127.0.0.1", PGPORT: "55432", ...process.env } }).toString().trim();
const PDF = { name: "Tài liệu.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4\ntrailer<<>>\n%%EOF\n") };

const open: Page[] = [];
test.afterEach(async () => { for (const p of open.splice(0)) await p.context().close(); });
async function as(browser: Browser, n: number, url: string) {
  const ctx = await browser.newContext({ baseURL: "http://127.0.0.1:4174", extraHTTPHeaders: { cookie: `__Host-community_session=e2etoken${n}` } });
  const page = await ctx.newPage();
  open.push(page);
  await page.goto(url);
  return page;
}
/** Vẽ PNG trong trình duyệt; `noise` làm tệp rất nặng (không nén được). */
const png = async (p: Page, w: number, h: number, noise = false) => Buffer.from(await p.evaluate(async ([w, h, noise]) => {
  const c = new OffscreenCanvas(w as number, h as number);
  const x = c.getContext("2d")!;
  const d = x.createImageData(c.width, c.height);
  for (let i = 0; i < d.data.length; i += 4) {
    d.data[i] = noise ? Math.random() * 256 : 30; d.data[i + 1] = noise ? Math.random() * 256 : 120; d.data[i + 2] = 200; d.data[i + 3] = 255;
  }
  x.putImageData(d, 0, 0);
  const b = new Uint8Array(await (await c.convertToBlob({ type: "image/png" })).arrayBuffer());
  let s = ""; for (let i = 0; i < b.length; i += 8192) s += String.fromCharCode(...b.subarray(i, i + 8192));
  return btoa(s);
}, [w, h, noise] as const), "base64");
const pick = async (p: Page, files: { name: string; mimeType: string; buffer: Buffer }[]) => {
  const [c] = await Promise.all([p.waitForEvent("filechooser"), p.getByRole("button", { name: "Đính kèm ảnh hoặc PDF" }).click()]);
  await c.setFiles(files);
};
const loaded = (p: Page, sel: string) => expect.poll(() => p.locator(sel).last().evaluate((i: HTMLImageElement) => i.complete && i.naturalWidth)).toBeGreaterThan(0);

test("câu hỏi có ảnh và PDF: người cùng lớp xem được, người ngoài không; tên tệp và lỗi hiện rõ", async ({ browser }) => {
  const lan = await as(browser, 1, `/c/${A}/ask`);
  await lan.getByLabel(/Tiêu đề/).fill("Sơ đồ luồng dữ liệu này đúng chưa?");
  await lan.getByLabel(/Nội dung/).fill("Nhờ mọi người xem giúp.");
  await pick(lan, [
    { name: "so-do.png", mimeType: "image/png", buffer: await png(lan, 900, 500) },
    { name: "gia-mao.png", mimeType: "image/png", buffer: Buffer.from("<svg onload='alert(1)'/>") },
    PDF,
  ]);
  const list = lan.getByRole("list", { name: "Tệp đính kèm" });
  await expect(list.getByRole("listitem")).toHaveCount(2);
  await expect(lan.getByRole("alert")).toContainText("gia-mao.png: Chỉ nhận ảnh");
  await expect(lan.getByLabel(/Nội dung/)).toHaveValue("Nhờ mọi người xem giúp."); // không lộ cú pháp
  expect((await new AxeBuilder({ page: lan }).analyze()).violations).toEqual([]);
  // Bản nháp giữ cả tệp.
  await expect.poll(() => lan.evaluate(() => Object.values(localStorage).join().match(/attachment:/g)?.length)).toBe(2);
  await lan.reload();
  await expect(list.getByRole("listitem")).toHaveCount(2);
  await lan.getByRole("button", { name: "Đăng câu hỏi" }).click();
  await expect(lan).toHaveURL(/\/q\//);
  await loaded(lan, "article .prose-content img");

  const mai = await as(browser, 2, new URL(lan.url()).pathname);
  await loaded(mai, "article .prose-content img");
  const src = (await mai.locator("article .prose-content img").getAttribute("src"))!;
  await expect(mai.getByRole("link", { name: /Tài liệu\.pdf \(PDF, / })).toBeVisible();
  await expect(mai.getByText("Đang kiểm tra an toàn")).toHaveCount(0, { timeout: 15_000 });
  const [dl] = await Promise.all([mai.waitForEvent("download"), mai.getByRole("link", { name: /Tài liệu\.pdf/ }).click()]);
  expect(dl.suggestedFilename()).toBe("Tài liệu.pdf");
  // Khung ảnh chiếm chỗ đúng tỉ lệ, không tràn.
  const box = (await mai.locator("article .prose-content img").boundingBox())!;
  expect(box.width / box.height).toBeCloseTo(900 / 500, 1);
  const out = await as(browser, 3, "/");
  expect((await out.request.get(src)).status()).toBe(404);
  expect((await new AxeBuilder({ page: mai }).analyze()).violations).toEqual([]);
});

test("chat: dán ảnh, bỏ bớt, gửi tin chỉ có ảnh; người kia nhận ngay; dòng trích dễ đọc", async ({ browser }) => {
  const lan = await as(browser, 1, TOPIC);
  const mai = await as(browser, 2, TOPIC);
  const box = lan.getByLabel("Soạn tin nhắn");
  await expect(box).toBeEditable();
  // Ô soạn không bị dựng lại trong lúc trang tải (sẽ mất chữ và tệp vừa nhập).
  const first = await box.elementHandle();
  await expect(lan.getByRole("heading", { name: "Đang tải…" })).toHaveCount(0);
  await expect(lan.locator(".chat-content").first()).toBeVisible();
  expect(await first!.evaluate((el) => el.isConnected)).toBe(true);
  const img = (await png(lan, 300, 200)).toString("base64");
  const paste = (name: string) => box.evaluate((el, [b64, name]) => {
    const dt = new DataTransfer();
    dt.items.add(new File([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))], name, { type: "image/png" }));
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  }, [img, name] as const);
  await paste("mot.png");
  await paste("hai.png");
  const chips = lan.getByRole("list", { name: "Tệp đính kèm" }).getByRole("listitem");
  await expect(chips.filter({ has: lan.locator("img") })).toHaveCount(2);
  await lan.getByRole("button", { name: "Bỏ tệp hai.png" }).click();
  await expect(chips).toHaveCount(1);
  await expect.poll(() => sql("SELECT count(*) FROM attachments WHERE name = 'hai.png'")).toBe("0");
  await lan.getByRole("button", { name: "Gửi", exact: true }).click();
  await expect(chips).toHaveCount(0);
  await loaded(mai, ".chat-content img");
  await expect(mai.getByRole("navigation", { name: /Chương 3/ }).getByText(/\[Tệp: mot\.png\]/)).toBeVisible();
  // Sửa tin: tệp hiện thành thẻ, thêm chữ thì tệp vẫn còn.
  const row = lan.locator("li", { has: lan.locator(".chat-content img") }).last();
  await row.hover();
  await row.getByRole("button", { name: /Thao tác/ }).click();
  await row.getByRole("button", { name: "Sửa" }).click();
  await lan.getByLabel("Sửa tin nhắn").fill("Ảnh chụp bài tập");
  await lan.getByRole("button", { name: "Lưu" }).click();
  await expect(mai.locator(".chat-content", { hasText: "Ảnh chụp bài tập" }).last().locator("img")).toHaveCount(1);
});

test("ảnh nặng hơn 5 MB được thu nhỏ trên máy người dùng rồi tải lên; tệp lạ bị báo ngay", async ({ browser }) => {
  const lan = await as(browser, 1, TOPIC);
  await expect(lan.getByLabel("Soạn tin nhắn")).toBeEditable();
  const big = await png(lan, 3000, 2400, true);
  expect(big.length).toBeGreaterThan(5 * 1024 * 1024);
  await pick(lan, [{ name: "anh-lon.png", mimeType: "image/png", buffer: big }, { name: "a.exe", mimeType: "application/x-msdownload", buffer: Buffer.from("MZ") }]);
  await expect(lan.getByRole("button", { name: "Bỏ tệp anh-lon.jpg" })).toBeVisible({ timeout: 15_000 });
  await expect(lan.getByRole("alert")).toContainText("a.exe: Chỉ nhận ảnh");
  expect(Number(sql("SELECT width * height FROM attachments WHERE name = 'anh-lon.jpg'"))).toBeLessThanOrEqual(6_000_000);
  await lan.getByRole("button", { name: "Bỏ tệp anh-lon.jpg" }).click();
});

/** Giữ khóa của trình quét (như freshclam lúc cập nhật) ⇒ tệp ở lại trạng thái chờ. Trả về hàm thả khóa. */
async function pauseScan(): Promise<() => void> {
  const p = spawn("flock", ["/tmp/e2e_scan.lock", "sh", "-c", "echo held; exec cat"], { stdio: ["pipe", "pipe", "inherit"] });
  await new Promise((r) => p.stdout.once("data", r));
  return () => p.stdin.end();
}

test("quét virus: đang chờ thì không ai tải được, quét xong tự mở mà không cần tải lại trang", async ({ browser }) => {
  const resume = await pauseScan();
  try {
    const lan = await as(browser, 1, `/c/${A}/ask`);
    await lan.getByLabel(/Tiêu đề/).fill("Tài liệu này còn hiệu lực không?");
    await lan.getByLabel(/Nội dung/).fill("Nhờ mọi người xem giúp.");
    await pick(lan, [{ ...PDF, name: "cho-quet.pdf" }]);
    await expect(lan.getByRole("list", { name: "Tệp đính kèm" })).toContainText("Đang kiểm tra an toàn, bạn vẫn đăng được");
    await lan.getByRole("button", { name: "Đăng câu hỏi" }).click();
    await expect(lan).toHaveURL(/\/q\//);
    const mai = await as(browser, 2, new URL(lan.url()).pathname);
    for (const p of [lan, mai]) {
      const link = p.getByRole("link", { name: /cho-quet\.pdf/ });
      await expect(p.getByText("Đang kiểm tra an toàn, chưa tải được")).toBeVisible();
      const url = p.url();
      await link.click({ force: true }); // không mở trang lỗi JSON
      expect(p.url()).toBe(url);
      expect((await p.request.get((await link.getAttribute("href"))!)).status()).toBe(409);
    }
    expect((await new AxeBuilder({ page: mai }).analyze()).violations).toEqual([]);
    resume();
    await expect(mai.getByText("Đang kiểm tra an toàn")).toHaveCount(0, { timeout: 20_000 });
    const [dl] = await Promise.all([mai.waitForEvent("download"), mai.getByRole("link", { name: /cho-quet\.pdf/ }).click()]);
    expect(dl.suggestedFilename()).toBe("cho-quet.pdf");
  } finally { resume(); }
});

test("quét virus: tệp có virus bị chặn; tác giả và người điều hành được báo; không đăng lại được", async ({ browser }) => {
  // Chuỗi thử vô hại của ngành, ghép lúc chạy để kho mã không bị báo nhầm.
  const bad = { ...PDF, name: "co-virus.pdf", buffer: Buffer.from("%PDF-1.4\n" + ["EICAR-STANDARD-", "ANTIVIRUS-TEST-", "FILE"].join("") + "\n%%EOF\n") };
  const resume = await pauseScan();
  let path: string;
  try {
    const lan = await as(browser, 1, `/c/${A}/ask`);
    await lan.getByLabel(/Tiêu đề/).fill("Tệp này mở không được?");
    await lan.getByLabel(/Nội dung/).fill("Nhờ mọi người xem giúp.");
    await pick(lan, [bad]);
    await lan.getByRole("button", { name: "Đăng câu hỏi" }).click();
    await expect(lan).toHaveURL(/\/q\//);
    path = new URL(lan.url()).pathname;
    resume();
    await expect(lan.getByText("Đã chặn: phát hiện virus")).toBeVisible({ timeout: 20_000 });
    expect((await new AxeBuilder({ page: lan }).analyze()).violations).toEqual([]);
    await expect.poll(() => sql("SELECT count(*) FILTER (WHERE type='file_blocked') || '/' || (count(*) FILTER (WHERE type='file_infected') > 0) FROM notifications WHERE type LIKE 'file\\_%'"), { timeout: 20_000 }).toBe("1/true");
    await lan.goto("/notifications");
    await expect(lan.getByText(/Tệp PDF của bạn trong "Tệp này mở không được\?" bị chặn/)).toBeVisible();
    // Trong ô soạn: thẻ báo bị chặn, và máy chủ từ chối đăng.
    await lan.goto(`/c/${A}/ask`);
    await lan.getByLabel(/Tiêu đề/).fill("Thử đăng lại tệp bị chặn");
    await lan.getByLabel(/Nội dung/).fill("Nội dung.");
    await pick(lan, [bad]);
    await expect(lan.getByRole("list", { name: "Tệp đính kèm" })).toContainText("Đã chặn: phát hiện virus", { timeout: 20_000 });
    await lan.getByRole("button", { name: "Đăng câu hỏi" }).click();
    await expect(lan.getByText(/Có tệp PDF bị chặn khi kiểm tra an toàn/)).toBeVisible();
  } finally { resume(); }
  const mai = await as(browser, 2, path);
  await expect(mai.getByText("Đã chặn: phát hiện virus")).toBeVisible();
});
