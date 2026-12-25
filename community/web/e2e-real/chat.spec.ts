import { execFileSync } from "node:child_process";
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Browser, type Page } from "@playwright/test";
import { schemeDifference } from "../e2e/pixels";

// Chat THẬT: hai trình duyệt → vite preview (/api, /ws) → community-api → PostgreSQL. Dữ liệu giả từ seed_chat.sql.
const A = "00000000-0000-7000-8000-00000000ca01";
const K = "00000000-0000-7000-8000-00000000cc02";
const T = (n: number) => `00000000-0000-7000-8000-00000000dd0${n}`;
const chat = (topic: string, ch = K) => `/c/${A}/chat/${ch}/${topic}`;
const sql = (q: string) => execFileSync("psql", ["-qAt", "-U", "postgres", "-d", "e2e_real", "-c", q], { env: { PGHOST: "127.0.0.1", PGPORT: "55432", ...process.env } }).toString().trim();

const open: Page[] = [];
test.afterEach(async () => { for (const p of open.splice(0)) await p.context().close(); }); // mỗi người tối đa 5 kết nối

async function as(browser: Browser, n: number, url: string, opts: Parameters<Browser["newContext"]>[0] = {}) {
  const ctx = await browser.newContext({ baseURL: "http://127.0.0.1:4174", extraHTTPHeaders: { cookie: `__Host-community_session=e2etoken${n}` }, ...opts });
  const page = await ctx.newPage();
  open.push(page);
  const ws = page.waitForEvent("websocket");
  await page.goto(url);
  await (await ws).waitForEvent("framereceived", (f) => String(f.payload).includes('"ready"'));
  return page;
}
const input = (p: Page) => p.getByLabel("Soạn tin nhắn");
const say = async (p: Page, t: string) => { await input(p).fill(t); await input(p).press("Enter"); };
const log = (p: Page) => p.getByRole("region", { name: "Tin nhắn" });
const topicLink = (p: Page, name: string) => p.getByRole("navigation", { name: /Chương 3/ }).getByRole("link", { name: new RegExp(name) });

test.describe.configure({ mode: "serial" });

test("hai người nhắn qua lại tức thì; Markdown an toàn; Shift+Enter xuống dòng", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(2)));
  const mai = await as(browser, 2, chat(T(2)));
  await input(lan).fill("**Quan trọng** <img src=x onerror=alert(1)>");
  await input(lan).press("Shift+Enter");
  await input(lan).pressSequentially("dòng hai");
  await input(lan).press("Enter");
  await expect(input(lan)).toHaveValue("");
  await expect(log(mai).locator("strong", { hasText: "Quan trọng" })).toBeVisible();
  await expect(log(mai).getByText("dòng hai")).toBeVisible();
  await expect(log(mai).locator("img")).toHaveCount(0);
  await say(mai, "Đã nhận nhé");
  await expect(log(lan).getByText("Đã nhận nhé")).toHaveCount(1);
  await expect(lan.getByText("Đang gửi…")).toHaveCount(0);
  // Trình đọc màn hình: một vùng status, không phải mỗi tin một thông báo.
  await expect(lan.getByRole("status").filter({ hasText: "Đã nhận nhé" })).toHaveCount(1);
});

test("chưa đọc: vạch đúng chỗ, về 0 khi đã xem (kể cả mở thẳng bằng liên kết), bền sau tải lại", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(1)));
  await expect(log(lan).getByText("Tin chưa đọc")).toBeVisible();
  await expect(topicLink(lan, "Câu hỏi bài tập 2")).not.toContainText("chưa đọc");
  await expect.poll(() => sql(`SELECT last_read_message_id = (SELECT last_message_id FROM chat_topics WHERE id='${T(1)}') FROM chat_read_cursors WHERE topic_id='${T(1)}' AND user_id::text LIKE '%a1'`)).toBe("t");
  // Tin ở topic khác: số tăng mà không cần tải lại.
  const mai = await as(browser, 2, chat(T(2)));
  await say(mai, "Có bản cập nhật");
  await expect(topicLink(lan, "Tài liệu tham khảo")).toContainText("1 tin chưa đọc");
  await topicLink(lan, "Tài liệu tham khảo").click();
  await expect(lan.getByRole("heading", { name: /Tài liệu tham khảo/ })).toBeFocused();
  await expect(topicLink(lan, "Tài liệu tham khảo")).not.toContainText("chưa đọc");
  await expect.poll(() => sql(`SELECT last_read_message_id = (SELECT last_message_id FROM chat_topics WHERE id='${T(2)}') FROM chat_read_cursors WHERE topic_id='${T(2)}' AND user_id::text LIKE '%a1'`)).toBe("t");
  await lan.reload();
  await expect(topicLink(lan, "Tài liệu tham khảo")).not.toContainText("chưa đọc");
});

test("phong thư: chỉ ra cuộc trò chuyện có tin mới, bấm vào thì tới vạch chưa đọc, đọc xong thì hết báo", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(1)));
  const mai = await as(browser, 2, chat(T(2)));
  await say(mai, "Nhớ nộp bài trước thứ Sáu");
  await expect(log(mai).getByText("Nhớ nộp bài trước thứ Sáu")).toBeVisible();
  await expect.poll(() => sql(`SELECT count(*) FROM chat_messages WHERE topic_id='${T(2)}' AND body_md='Nhớ nộp bài trước thứ Sáu'`)).toBe("1");
  const mail = lan.getByRole("button", { name: /^Tin nhắn/ });
  await mail.click();
  const row = lan.getByRole("list", { name: "Chưa đọc" }).getByRole("link", { name: /Tài liệu tham khảo/ });
  await expect(row).toContainText("Nhớ nộp bài trước thứ Sáu");
  await expect(row).toContainText("1 tin chưa đọc");
  await row.click();
  await expect(lan).toHaveURL(new RegExp(`${T(2)}$`));
  await expect(log(lan).getByText("Tin chưa đọc")).toBeVisible();
  await expect.poll(() => sql(`SELECT last_read_message_id = (SELECT last_message_id FROM chat_topics WHERE id='${T(2)}') FROM chat_read_cursors WHERE topic_id='${T(2)}' AND user_id::text LIKE '%a1'`)).toBe("t");
  await mail.click();
  await expect(lan.getByRole("region", { name: "Tin nhắn mới" }).getByRole("link", { name: /Tài liệu tham khảo/ })).not.toContainText("chưa đọc");
});

test("mất mạng: hiện dải nối lại, tin chờ được gửi đúng MỘT lần, tin bị lỡ được bù", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(2)));
  const mai = await as(browser, 2, chat(T(2)));
  await lan.context().setOffline(true);
  await expect(lan.getByText(/Đang kết nối lại/)).toBeVisible();
  await say(lan, "gõ lúc mất mạng");
  await expect(lan.getByText("Chờ kết nối để gửi…")).toBeVisible();
  await say(mai, "Lan có thấy tin này không?");
  await expect(log(lan).getByText("Lan có thấy tin này không?")).toHaveCount(0);
  await lan.context().setOffline(false);
  await expect(log(lan).getByText("Lan có thấy tin này không?")).toBeVisible({ timeout: 15_000 });
  await expect(log(mai).getByText("gõ lúc mất mạng")).toHaveCount(1);
  await expect(lan.getByText(/Đang kết nối lại|Chờ kết nối/)).toHaveCount(0);
  expect(sql("SELECT count(*) FROM chat_messages WHERE body_md = 'gõ lúc mất mạng'")).toBe("1");
});

test("máy chủ khởi động lại: tự nối lại, tải lại phần đã lỡ, chat tiếp được", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(2)));
  const mai = await as(browser, 2, chat(T(2)));
  execFileSync("./e2e-real/stack.sh", ["restart-api"], { stdio: "inherit" });
  await expect(lan.getByText(/Đang kết nối lại/)).toHaveCount(0, { timeout: 15_000 });
  await say(lan, "sau khi khởi động lại");
  await expect(log(mai).getByText("sau khi khởi động lại")).toHaveCount(1, { timeout: 15_000 });
});

test("sửa và xóa tin: người kia thấy ngay; người khác không có nút Sửa", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(2)));
  const mai = await as(browser, 2, chat(T(2)));
  const binh = await as(browser, 4, chat(T(2)));
  await say(lan, "tin viết sia");
  const row = (p: Page, t: string) => log(p).getByRole("listitem").filter({ hasText: t }).last();
  await expect(row(mai, "tin viết sia")).toBeVisible();
  await row(mai, "tin viết sia").getByRole("button", { name: /Thao tác/ }).click();
  await expect(row(mai, "tin viết sia").getByRole("button", { name: "Sửa" })).toHaveCount(0);
  await expect(row(mai, "tin viết sia").getByRole("button", { name: "Báo cáo" })).toBeVisible();
  // Toàn bộ bằng bàn phím.
  await row(lan, "tin viết sia").getByRole("button", { name: /Thao tác/ }).focus();
  await lan.keyboard.press("Enter");
  await row(lan, "tin viết sia").getByRole("button", { name: "Sửa" }).press("Enter");
  await expect(lan.getByLabel("Sửa tin nhắn")).toBeFocused();
  await lan.getByLabel("Sửa tin nhắn").fill("tin viết đúng");
  await lan.getByRole("button", { name: "Lưu" }).press("Enter");
  await expect(row(mai, "tin viết đúng")).toContainText("(đã sửa)");
  await expect(row(lan, "tin viết đúng").getByRole("button", { name: /Thao tác/ })).toBeFocused();
  await lan.keyboard.press("Enter");
  await row(lan, "tin viết đúng").getByRole("button", { name: "Xóa" }).click();
  await lan.getByRole("button", { name: "Xóa tin" }).click();
  await expect(log(binh).getByText("Tin nhắn đã được tác giả xóa")).toBeVisible();
  await expect(log(binh).getByText("tin viết đúng")).toHaveCount(0);
  await expect(row(mai, "tin viết đúng")).toContainText("chỉ còn điều hành viên thấy"); // quy tắc T1

});

test("tạo chủ đề mới: người khác thấy trong danh sách ngay", async ({ browser }) => {
  const mai = await as(browser, 2, chat(T(2)));
  const lan = await as(browser, 1, `/c/${A}/chat/${K}`);
  await lan.getByRole("link", { name: "Chủ đề mới" }).click();
  await lan.getByLabel(/Tên chủ đề/).fill("Phạm vi áp dụng SoA");
  await lan.getByLabel("Tin nhắn đầu tiên").fill("SoA có cần liệt kê biện pháp bị loại trừ không?");
  await lan.getByRole("button", { name: "Tạo chủ đề" }).click();
  await expect(log(lan).getByText(/biện pháp bị loại trừ/)).toBeVisible();
  await expect(topicLink(mai, "Phạm vi áp dụng SoA")).toContainText("1 tin chưa đọc");
});

test("reaction: hai bên thấy ngay, mỗi người thấy đúng phần mình; dùng được bằng bàn phím; lỗi thì hoàn tác", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(2)));
  const mai = await as(browser, 2, chat(T(2)));
  await say(lan, "tin để thả reaction");
  const row = (p: Page) => log(p).getByRole("listitem").filter({ hasText: "tin để thả reaction" }).last();
  const like = (p: Page) => row(p).getByRole("button", { name: /^Thích, / });
  await row(mai).getByRole("button", { name: /Thao tác/ }).focus();
  await mai.keyboard.press("Enter");
  await mai.keyboard.press("Escape");
  await expect(row(mai).getByRole("group", { name: "Thả reaction" })).toHaveCount(0);
  await mai.keyboard.press("Enter");
  await row(mai).getByRole("group", { name: "Thả reaction" }).getByRole("button", { name: "Thích", exact: true }).press("Enter");
  await expect(row(mai).getByRole("button", { name: /Thao tác/ })).toBeFocused();
  await expect(like(mai)).toHaveAttribute("aria-pressed", "true");
  await expect(like(lan)).toHaveAttribute("aria-pressed", "false");
  await like(lan).click();
  await expect(like(mai)).toHaveAccessibleName(/2 người: .*, .*/);
  await expect(like(lan)).toHaveAttribute("aria-pressed", "true");
  const axe = await new AxeBuilder({ page: lan }).analyze();
  expect(axe.violations).toEqual([]);
  await like(mai).click();
  await expect(like(lan)).toHaveAccessibleName(/1 người/);
  await lan.reload();
  await expect(like(lan)).toHaveAttribute("aria-pressed", "true");
  await lan.route("**/reactions/**", (r) => r.fulfill({ status: 500, body: "{}" }));
  await like(lan).click();
  await expect(row(lan).getByRole("alert")).toBeVisible();
  await expect(like(lan)).toHaveAttribute("aria-pressed", "true");
});

test("nhắc tên: gợi ý bằng bàn phím, người được nhắc có thông báo, đọc xong thì chuông hết báo", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(2)));
  const box = input(lan);
  await box.pressSequentially("Nhờ @binh");
  const list = lan.getByRole("listbox", { name: /Gợi ý/ });
  await expect(list.getByRole("option", { name: /Trần Văn Bình/ })).toHaveAttribute("aria-selected", "true");
  expect((await new AxeBuilder({ page: lan }).analyze()).violations).toEqual([]);
  await box.press("Enter"); // chèn tên, chưa gửi
  await expect(list).toHaveCount(0);
  await expect(box).toHaveValue("Nhờ @Trần Văn Bình ");
  await box.pressSequentially("xem giúp phần này");
  await box.press("Enter");
  await expect(box).toHaveValue("");
  await expect(log(lan).getByText("@Trần Văn Bình xem giúp phần này")).toBeVisible();
  await expect(log(lan).getByText("](user:")).toHaveCount(0);
  await expect(topicLink(lan, "Tài liệu tham khảo")).not.toContainText("user:");

  await expect.poll(() => sql("SELECT count(*) FROM notifications WHERE type='mention' AND object_kind='chat_topic' AND user_id::text LIKE '%a4' AND read_at IS NULL"), { timeout: 15_000 }).toBe("1");
  const ctx = await browser.newContext({ baseURL: "http://127.0.0.1:4174", extraHTTPHeaders: { cookie: "__Host-community_session=e2etoken4" } });
  const binh = await ctx.newPage();
  open.push(binh);
  await binh.goto("/notifications");
  await expect(binh.getByRole("link", { name: /^Thông báo, 1 chưa đọc/ })).toBeVisible();
  await binh.getByRole("link", { name: /đã nhắc đến bạn trong cuộc trò chuyện "Tài liệu tham khảo/ }).click();
  await expect(log(binh).getByText("xem giúp phần này")).toBeVisible();
  await expect.poll(() => sql("SELECT count(*) FROM notifications WHERE object_kind='chat_topic' AND user_id::text LIKE '%a4' AND read_at IS NULL"), { timeout: 15_000 }).toBe("0");
  await binh.goto("/notifications");
  await expect(binh.getByRole("link", { name: "Thông báo", exact: true })).toBeVisible();
});

test("không có quyền: Hoa (khóa B) không mở được chat khóa A; Dũng bị xóa khỏi lớp thì nội dung biến mất", async ({ browser }) => {
  const ctx = await browser.newContext({ baseURL: "http://127.0.0.1:4174", extraHTTPHeaders: { cookie: "__Host-community_session=e2etoken3" } });
  const hoa = await ctx.newPage();
  for (const url of [chat(T(1)), `/chat-topics/${T(1)}`]) {
    await hoa.goto(url);
    await expect(hoa.getByRole("alert")).toContainText("Không tìm thấy");
    await expect(hoa.getByText("Bài tập 2 yêu cầu")).toHaveCount(0);
  }
  const dung = await as(browser, 5, chat(T(1)));
  await expect(log(dung).getByText("Bài tập 2 yêu cầu")).toBeVisible();
  sql(`DELETE FROM memberships WHERE user_id = '00000000-0000-7000-8000-0000000000a5'`);
  await say(await as(browser, 2, chat(T(1))), "tin sau khi Dũng rời lớp");
  await expect(dung.getByText("Bài tập 2 yêu cầu")).toHaveCount(0);
  await expect(dung.getByText("tin sau khi Dũng rời lớp")).toHaveCount(0);
  await expect(dung.getByText(/không còn quyền xem/)).toBeVisible();
});

test("mobile: ba màn kênh → chủ đề → hội thoại và quay lại; liên kết thông báo mở đúng chỗ", async ({ browser }) => {
  const p = await as(browser, 1, `/c/${A}/chat`, { viewport: { width: 375, height: 700 }, hasTouch: true, isMobile: true });
  await p.getByRole("link", { name: /Chương 3/ }).tap();
  await expect(p.getByRole("heading", { name: /Chương 3/ })).toBeFocused();
  await p.getByRole("link", { name: /Câu hỏi bài tập 2/ }).tap();
  await expect(input(p)).toBeVisible();
  await expect(p.getByRole("navigation", { name: "Kênh" })).toBeHidden();
  await p.getByRole("link", { name: "Về danh sách chủ đề" }).tap();
  await p.getByRole("link", { name: "Về danh sách kênh" }).tap();
  await expect(p.getByRole("link", { name: /Ôn thi/ })).toBeVisible();
  await p.goto(`/chat-topics/${T(1)}`);
  await expect(p).toHaveURL(new RegExp(`${T(1)}$`));
});

test("lịch sử dài: tải tin cũ không nhảy vị trí; đang đọc tin cũ thì tin mới không kéo xuống", async ({ browser }) => {
  const OT = "00000000-0000-7000-8000-00000000cc03";
  const lan = await as(browser, 1, chat(T(6), OT));
  const top = (t: string) => log(lan).getByText(t, { exact: true }).evaluate((e) => Math.round(e.getBoundingClientRect().top));
  await expect(log(lan).getByText("Ghi chú số 230.", { exact: true })).toBeInViewport();
  await log(lan).evaluate((e) => { e.scrollTop = 0; });
  const before = await top("Ghi chú số 131.");
  await lan.getByRole("button", { name: "Tải tin cũ hơn" }).click();
  await expect(log(lan).getByText("Ghi chú số 100.", { exact: true })).toHaveCount(1);
  expect(Math.abs((await top("Ghi chú số 131.")) - before)).toBeLessThanOrEqual(2);
  const mai = await as(browser, 2, chat(T(6), OT));
  await say(mai, "tin mới khi Lan đang đọc tin cũ");
  await expect(lan.getByRole("button", { name: "↓ 1 tin mới" })).toBeVisible();
  expect(Math.abs((await top("Ghi chú số 131.")) - before)).toBeLessThanOrEqual(2);
  await lan.getByRole("button", { name: "↓ 1 tin mới" }).click();
  await expect(log(lan).getByText("tin mới khi Lan đang đọc tin cũ")).toBeInViewport();
  await expect(lan.getByRole("button", { name: /↓/ })).toHaveCount(0);
});

test("bộ gõ tiếng Việt: Enter khi đang ghép dấu không gửi tin", async ({ browser }) => {
  const lan = await as(browser, 1, chat(T(2)));
  await input(lan).fill("đang gõ dở");
  await input(lan).evaluate((e) => e.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", isComposing: true, bubbles: true, cancelable: true })));
  await lan.waitForTimeout(300);
  await expect(input(lan)).toHaveValue("đang gõ dở");
  await input(lan).press("Enter");
  await expect(log(lan).getByText("đang gõ dở")).toHaveCount(1);
});

test("gửi quá nhanh: tin bị từ chối không mất, gửi lại được, và còn sau khi tải lại trang", async ({ browser }) => {
  const binh = await as(browser, 4, chat(T(2)));
  // Hạn mức tính theo phút đồng hồ: đừng bắt đầu sát ranh giới, nếu không 32 tin rơi vào hai cửa sổ.
  const left = 60_000 - (Date.now() % 60_000);
  if (left < 10_000) await binh.waitForTimeout(left + 200);
  for (let i = 0; i < 32; i++) await say(binh, `dồn dập ${i}.`);
  await expect(binh.getByText(/Chưa gửi: .*quá nhanh/).first()).toBeVisible();
  await expect(binh.getByText("Đang gửi…")).toHaveCount(0); // mọi tin đã có kết quả rồi mới đếm
  const kept = await binh.getByRole("button", { name: "Gửi lại" }).count();
  expect(kept).toBeGreaterThan(0);
  await binh.reload();
  await expect(binh.getByRole("button", { name: "Gửi lại" })).toHaveCount(kept);
  sql("DELETE FROM rate_limits");
  await binh.getByRole("button", { name: "Gửi lại" }).first().click();
  await expect(binh.getByRole("button", { name: "Gửi lại" })).toHaveCount(kept - 1);
  for (let i = 1; i < kept; i++) await binh.getByRole("button", { name: "Bỏ tin này" }).first().click();
  await expect(binh.getByText(/Chưa gửi/)).toHaveCount(0);
});

test("mất xác nhận: máy chủ đã ghi tin nhưng ack không về ⇒ gửi lại không nhân đôi", async ({ browser }) => {
  const ctx = await browser.newContext({ baseURL: "http://127.0.0.1:4174", extraHTTPHeaders: { cookie: "__Host-community_session=e2etoken1" } });
  const lan = await ctx.newPage();
  open.push(lan);
  let eaten = 0;
  await lan.routeWebSocket(/\/ws$/, (ws) => {
    const server = ws.connectToServer();
    server.onMessage((m) => {
      if (eaten === 0 && String(m).includes('"type":"ack"')) { eaten++; void ws.close({ code: 1011 }); void server.close(); }
      else ws.send(m);
    });
  });
  await lan.goto(chat(T(2)));
  await expect(log(lan).getByRole("listitem").first()).toBeVisible();
  await say(lan, "tin mất xác nhận");
  await expect.poll(() => eaten).toBe(1);
  await expect(log(lan).getByText("tin mất xác nhận")).toHaveCount(1, { timeout: 10_000 });
  await expect(lan.getByText(/Đang gửi|Chờ kết nối/)).toHaveCount(0, { timeout: 10_000 });
  expect(sql("SELECT count(*) FROM chat_messages WHERE body_md = 'tin mất xác nhận'")).toBe("1");
});

test("mở quá 5 tab: tab cũ nhất dừng và nói rõ, bấm để dùng lại", async ({ browser }) => {
  const first = await as(browser, 1, chat(T(2)));
  for (let i = 0; i < 5; i++) await as(browser, 1, chat(T(2)));
  await expect(first.getByText(/quá nhiều tab/)).toBeVisible();
  await first.getByRole("button", { name: "Dùng tab này" }).click();
  await expect(first.getByText(/quá nhiều tab/)).toHaveCount(0);
});

for (const scheme of ["light", "dark"] as const) {
  for (const [vp, size] of [["desktop", { width: 1280, height: 800 }], ["mobile", { width: 375, height: 700 }]] as const) {
    test(`axe chat: ${scheme} · ${vp}`, async ({ browser }) => {
      const p = await as(browser, 1, `/c/${A}/chat`, { viewport: size, colorScheme: scheme });
      const check = async (what: string) => {
        await p.mouse.move(0, 0);
        const r = await new AxeBuilder({ page: p }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
        expect(r.violations, `${what}: ${JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html.slice(0, 200)) })))}`).toEqual([]);
      };
      await expect(p.getByRole("link", { name: /Ôn thi/ })).toBeVisible();
      await check("kênh");
      await p.goto(`/c/${A}/chat/${K}`);
      await expect(p.getByRole("link", { name: /Câu hỏi bài tập 2/ })).toBeVisible();
      await check("chủ đề");
      await p.goto(`/c/${A}/chat/${K}?new=1`);
      await expect(p.getByLabel("Tin nhắn đầu tiên")).toBeVisible();
      await check("chủ đề mới");
      await p.goto(chat(T(2)));
      await expect(log(p).getByText("Tin nhắn đã được tác giả xóa").first()).toBeVisible();
      await log(p).getByRole("button", { name: /Thao tác/ }).last().click();
      await check("hội thoại + thao tác");
      await p.context().setOffline(true);
      await expect(p.getByText(/Đang kết nối lại/)).toBeVisible();
      await input(p).fill("chờ gửi");
      await p.getByRole("button", { name: "Gửi", exact: true }).click();
      await check("mất mạng + tin chờ");
    });
  }
}

test("luôn sáng: chat trên máy để chế độ tối giống hệt chế độ sáng", async ({ browser }) => {
  const p = await as(browser, 1, chat(T(2)), { colorScheme: "dark" });
  await expect(log(p).getByText("Tin nhắn đã được tác giả xóa").first()).toBeVisible();
  await input(p).fill("đang soạn");
  await p.waitForLoadState("networkidle");
  await p.mouse.move(0, 0);
  expect(await schemeDifference(p)).toBeLessThanOrEqual(2);
});

test("reflow 320px và phóng 400% (320×256): không cuộn ngang, ô soạn vẫn tới được", async ({ browser }) => {
  const p = await as(browser, 1, `/c/${A}/chat`, { viewport: { width: 320, height: 256 } });
  for (const url of [`/c/${A}/chat`, `/c/${A}/chat/${K}`, `/c/${A}/chat/${K}?new=1`, chat(T(1))]) {
    await p.goto(url);
    await p.waitForLoadState("networkidle");
    expect(await p.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth), url).toBeLessThanOrEqual(0);
  }
  await input(p).scrollIntoViewIfNeeded();
  await expect(input(p)).toBeInViewport();
});
