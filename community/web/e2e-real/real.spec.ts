import { expect, test, type BrowserContext } from "@playwright/test";

// e2e THẬT (trình duyệt → vite preview → community-api → PostgreSQL). Dữ liệu giả từ e2e-real/seed.sql.
const A = "00000000-0000-7000-8000-00000000ca01";
const B_QUESTION = "00000000-0000-7000-8000-0000000000b9";
const COOKIE = "__Host-community_session";

// Cookie __Host- bắt buộc Secure nên trình duyệt không nhận trên http://; gửi bằng header (cùng giá trị API kiểm tra).
async function as(context: BrowserContext, n: 1 | 2 | 3 | 9 | 0) {
  await context.setExtraHTTPHeaders(n === 0 ? {} : { cookie: `${COOKIE}=e2etoken${n}` });
}

test.describe.configure({ mode: "serial" });

const TITLE = "Làm sao đánh giá rủi ro tài sản thông tin?";
let questionUrl = "";

test("Lan đặt câu hỏi → xem lại trong danh sách → tìm thấy bằng tìm kiếm (không dấu)", async ({ page, context }) => {
  await as(context, 1);
  await page.goto(`/c/${A}/ask`);
  await page.getByLabel(/Tiêu đề/).fill(TITLE);
  await page.getByLabel(/Nội dung/).fill("Tôi cần **quy trình** kiểm toán nội bộ cho ISMS.\n\n<script>alert(1)</script>");
  await page.getByRole("button", { name: "Đăng câu hỏi" }).click();
  await expect(page).toHaveURL(/\/q\//);
  questionUrl = page.url();
  await expect(page.getByRole("heading", { name: TITLE })).toBeVisible();
  await expect(page.locator("article strong", { hasText: "quy trình" })).toBeVisible();
  await expect(page.locator("article script")).toHaveCount(0); // XSS bị lọc ở server

  await page.goto(`/c/${A}`);
  await expect(page.getByText(TITLE)).toBeVisible();

  await page.goto(`/search?q=${encodeURIComponent("kiem toan")}&c=${A}`);
  await expect(page.getByText(/kiểm toán|kiem toan/i).first()).toBeVisible();
});

test("Mai (moderator) trả lời; Lan thấy câu trả lời và vote (bền vững sau tải lại)", async ({ page, context }) => {
  await as(context, 2);
  await page.goto(questionUrl);
  await page.getByLabel(/Câu trả lời của bạn/).fill("Dùng ma trận khả năng × tác động.");
  await page.getByRole("button", { name: "Đăng trả lời" }).click();
  await expect(page.getByRole("region", { name: /Trả lời của .*Mai/ })).toBeVisible();

  await as(context, 1);
  await page.goto(questionUrl);
  const ans = page.getByRole("region", { name: /Trả lời của .*Mai/ });
  await expect(ans).toContainText("ma trận");
  await ans.getByRole("button", { name: /Hữu ích/ }).click();
  await expect(ans.getByLabel("Điểm")).toHaveText("1");
  await page.reload();
  await expect(page.getByRole("region", { name: /Trả lời của .*Mai/ }).getByLabel("Điểm")).toHaveText("1"); // bền vững sau tải lại
});

test("Cô lập: Lan không thấy nội dung community B (UI và API đều 404)", async ({ page, context }) => {
  await as(context, 1);
  await page.goto(`/q/${B_QUESTION}`);
  await expect(page.getByText("Không tìm thấy câu hỏi.")).toBeVisible();
  await expect(page.getByText("Nội dung bí mật")).toHaveCount(0);
  const r = await page.request.get(`/api/questions/${B_QUESTION}`);
  expect(r.status()).toBe(404);
  const s = await page.request.get(`/api/search?q=${encodeURIComponent("bí mật")}`);
  expect(await s.text()).not.toContain("Tài liệu mật");
});

test("Chưa đăng nhập: API trả 401 và không rò rỉ dữ liệu", async ({ page, context }) => {
  await as(context, 0);
  const r = await page.request.get(`/api/questions/${B_QUESTION}`);
  expect(r.status()).toBe(401);
  expect(await r.text()).not.toContain("bí mật");
});

test("Diễn đàn: Lan tạo chủ đề và đăng bài trả lời", async ({ page, context }) => {
  await as(context, 1);
  await page.goto(`/c/${A}/forum/new`);
  await page.getByLabel("Tiêu đề").fill("Phạm vi của ISMS nên gồm những gì?");
  await page.getByLabel(/Nội dung/).fill("Bài mở đầu về phạm vi.");
  await page.getByRole("button", { name: "Đăng chủ đề" }).click();
  await expect(page).toHaveURL(/\/t\//);
  await expect(page.getByText("Bài mở đầu về phạm vi.")).toBeVisible();
  await page.getByLabel(/Bài viết của bạn/).fill("Bổ sung: ranh giới vật lý.");
  await page.getByRole("button", { name: "Đăng bài" }).click();
  await expect(page.getByText("Bổ sung: ranh giới vật lý.")).toBeVisible();
});

test("Kiểm duyệt: Lan báo cáo câu trả lời của Mai → Mai gỡ → nội dung biến mất; Lan không vào được hàng đợi", async ({ page, context }) => {
  // Lan báo cáo câu hỏi của chính Mai? Mai đã trả lời; Lan báo cáo câu trả lời đó.
  await as(context, 1);
  await page.goto(questionUrl);
  const ans = page.getByRole("region", { name: /Trả lời của .*Mai/ });
  await ans.getByRole("button", { name: "Báo cáo" }).click();
  await ans.getByLabel("Lý do báo cáo").fill("Quảng cáo trá hình");
  await ans.getByRole("button", { name: "Gửi báo cáo" }).click();
  await expect(ans.getByText("Đã gửi báo cáo")).toBeVisible();

  const forbidden = await page.request.get(`/api/communities/${A}/review-queue`);
  expect(forbidden.status()).toBe(403); // thành viên thường không xem được hàng đợi

  await as(context, 2);
  await page.goto(`/c/${A}/moderation`);
  await expect(page.getByText("Quảng cáo trá hình")).toBeVisible();
  await page.getByLabel(/Lý do \(bắt buộc/).first().fill("Vi phạm quy định");
  await page.getByRole("button", { name: "Gỡ nội dung" }).click();
  await expect(page.getByText("Quảng cáo trá hình")).toHaveCount(0);

  await as(context, 1);
  await page.goto(questionUrl);
  await expect(page.getByText("Dùng ma trận")).toHaveCount(0);
});

test("ảnh đại diện lưu trên máy chủ: người cùng cộng đồng thấy ảnh, số thành viên khớp dữ liệu", async ({ browser }) => {
  const lan = await browser.newContext();
  const mai = await browser.newContext();
  await as(lan, 1);
  await as(mai, 2);
  const page = await lan.newPage();
  await page.goto("/me/avatar");
  await page.getByRole("radio", { name: "Ảnh số 12", exact: true }).check({ force: true });
  await page.getByRole("button", { name: "Lưu ảnh đại diện" }).click();
  await expect(page.getByText("Đã lưu ảnh đại diện.")).toBeVisible();
  await page.reload();
  await expect(page.getByRole("radio", { name: "Ảnh số 12", exact: true })).toBeChecked();

  const other = await mai.newPage();
  await other.goto(questionUrl);
  await expect(other.getByRole("heading", { name: TITLE })).toBeVisible();
  await expect(other.locator('article img[src*="12"]').first()).toBeVisible();

  // Đổi ở nơi khác (LMS, thẻ khác) rồi quay lại thẻ đang mở: thấy ảnh mới, không cần tải lại trang.
  const put = await page.request.put("/api/me/avatar", { data: { avatar: 21 }, headers: { origin: new URL(page.url()).origin } });
  expect(put.status()).toBe(200);
  for (const p of [page, other]) await p.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await expect(page.getByRole("radio", { name: "Ảnh số 21", exact: true })).toBeChecked();
  await expect(other.locator('article img[src*="21"]').first()).toBeVisible();

  const { member_count } = (await (await other.request.get(`/api/communities/${A}`)).json()) as { member_count: number };
  expect(member_count).toBeGreaterThan(1);
  await other.goto("/groups");
  await expect(other.getByText(`${member_count} thành viên`).first()).toBeVisible();
  await lan.close();
  await mai.close();
});

test("Quản trị LMS không ghi danh vẫn quản lý chuyên mục và thấy mọi cộng đồng; học viên thì không", async ({ browser }) => {
  const admin = await browser.newContext();
  const lan = await browser.newContext();
  await as(admin, 9);
  await as(lan, 1);
  const page = await admin.newPage();
  await page.goto("/");
  await page.getByRole("button", { name: /Tài khoản của/ }).click();
  await page.getByRole("link", { name: "Quản lý chuyên mục" }).click();
  await page.getByLabel("Cộng đồng", { exact: true }).selectOption(A);
  const form = page.getByRole("form", { name: "Thêm chuyên mục" });
  await form.getByLabel("Tên chuyên mục").fill("Thông báo khóa học");
  await form.getByLabel("Ai được mở thảo luận").selectOption("staff");
  await form.getByRole("button", { name: "Tạo chuyên mục" }).click();
  await expect(page.getByRole("button", { name: "Sửa Thông báo khóa học" })).toBeVisible();
  await page.goto(`/c/${A}/forum/new`);
  await page.locator("#post-cat").selectOption({ label: "Thông báo khóa học" });
  await page.getByLabel("Tiêu đề").fill("Lịch ôn tập tuần này");
  await page.getByLabel(/Nội dung/).fill("Ôn chương 4.");
  await page.getByRole("button", { name: "Đăng chủ đề" }).click();
  await expect(page).toHaveURL(/\/t\//);
  const url = page.url();
  await page.goto(`/c/${A}/moderation`);
  await page.getByRole("button", { name: "Nhật ký" }).click();
  await expect(page.getByText('Tạo chuyên mục "Thông báo khóa học"')).toBeVisible();

  // Học viên đọc được bài, nhưng không có chuyên mục đó khi đăng và không vào được trang quản lý.
  const other = await lan.newPage();
  await other.goto(url);
  await expect(other.getByText("Ôn chương 4.")).toBeVisible();
  await other.goto(`/c/${A}/forum/new`);
  await expect(other.locator("#post-cat option")).toHaveText(["Thảo luận chung"]);
  await other.getByRole("button", { name: /Tài khoản của/ }).click();
  await expect(other.getByRole("link", { name: "Đổi ảnh đại diện" })).toBeVisible();
  await expect(other.getByRole("link", { name: "Quản lý chuyên mục" })).toHaveCount(0);
  await other.goto("/categories");
  await expect(other.getByRole("alert")).toHaveText("Bạn không quản trị cộng đồng nào.");
  await admin.close();
  await lan.close();
});
