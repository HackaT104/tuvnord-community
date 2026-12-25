import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

for (const scheme of ["light", "dark"] as const) {
  for (const [name, status] of [["chưa đăng nhập", 401], ["đã đăng nhập", 200]] as const) {
    test(`axe: ${name}, giao diện ${scheme}`, async ({ page }) => {
      await page.emulateMedia({ colorScheme: scheme });
      await page.route("**/api/communities", (r) =>
        r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([
          { id: "a", kind: "global", slug: "global", name: "Cộng đồng chung", role: "member", access: "full", member_count: 1204, cover_url: null },
          { id: "b", kind: "course", slug: "c", name: "Khóa ISO 27001", role: "moderator", access: "readonly", member_count: 1204, cover_url: null },
        ]) }),
      );
      await page.route("**/api/me", (r) =>
        r.fulfill({ status, contentType: "application/json", body: status === 200 ? JSON.stringify({ id: "1", display_name: "Nguyễn Thị Ánh", role: "learner" }) : "{}" }),
      );
      await page.goto("/");
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      if (status === 200) await expect(page.getByRole("heading", { name: "Cộng đồng của tôi", level: 2 })).toBeVisible();
      await page.waitForLoadState("networkidle");
      const r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
      expect(r.violations, JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html) })))).toEqual([]);
    });
  }
}

test("bàn phím: Tab đầu tiên tới skip link, rồi tới nội dung chính", async ({ page }) => {
  await page.route("**/api/me", (r) => r.fulfill({ status: 401, body: "{}" }));
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible(); // giao diện đã dựng xong
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: /Bỏ qua đến nội dung chính/ })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#main$/);
});

test("tiếng Việt hiển thị đủ dấu", async ({ page }) => {
  await page.route("**/api/me", (r) => r.fulfill({ status: 401, body: "{}" }));
  await page.goto("/");
  await expect(page.getByText("Đăng nhập bằng tài khoản LMS để xem câu hỏi và thảo luận.")).toBeVisible();
});

const ME = { id: "1", display_name: "Nguyễn Thị Ánh", role: "learner" };
for (const scheme of ["light", "dark"] as const) {
  test(`axe: danh sách câu hỏi, đặt câu hỏi, chi tiết câu hỏi (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    const ok = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
    await page.route("**/api/me", (r) => r.fulfill(ok(ME)));
    await page.route("**/api/communities/c1/questions*", (r) =>
      r.fulfill(ok({ items: [{ id: "q1", author_id: "u", author_name: "Trần Văn Bình", title: "Làm thế nào để đánh giá rủi ro theo ISO 27001?", status: "open", score: 0, answer_count: 1, has_accepted_answer: false, tags: [{ slug: "iso", name: "ISO 27001" }], last_activity_at: "", created_at: "" }], next_cursor: "abc" })),
    );
    await page.route("**/api/questions/q1/answers", (r) =>
      r.fulfill(ok([{ id: "a1", question_id: "q1", author_id: "u", author_name: "Lê Thị Cúc", body_html: "<p>Bắt đầu từ <strong>kiểm kê tài sản</strong>.</p><ul><li>Bước 1</li></ul>", status: "visible", score: 0, created_at: "", updated_at: "" }])),
    );
    await page.route("**/api/**/comments", (r) =>
      r.fulfill(ok([{ id: "c1", author_id: "u", author_name: "Phạm Dũng", body: "Cảm ơn bạn!", status: "visible", created_at: "" }])),
    );
    await page.route("**/api/questions/q1", (r) =>
      r.fulfill(ok({ id: "q1", community_id: "c1", author_id: "u", author_name: "Trần Văn Bình", title: "Làm thế nào để đánh giá rủi ro theo ISO 27001?", body_html: "<p>Mình mới học, cần <em>hướng dẫn</em>. <a href=\"https://example.com\">Tài liệu</a></p>", status: "open", score: 3, answer_count: 1, accepted_answer_id: "a1", tags: [{ slug: "iso", name: "ISO 27001" }], created_at: "", updated_at: "" })),
    );
    await page.route("**/api/questions/q1/my-votes", (r) => r.fulfill(ok({ question: 1, answers: { a1: 0 } })));
    await page.route("**/api/communities/c1/tags", (r) => r.fulfill(ok([{ id: "t1", slug: "iso", name: "ISO 27001" }, { id: "t2", slug: "an-toan", name: "An toàn thông tin" }])));
    for (const [url, ready] of [["/c/c1", "Làm thế nào để đánh giá rủi ro theo ISO 27001?"], ["/c/c1/ask", "Đặt câu hỏi"], ["/q/q1", "Bắt đầu từ"]] as const) {
      await page.goto(url);
      await expect(page.getByText(ready).first()).toBeVisible();
      await page.waitForLoadState("networkidle");
      const r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
      expect(r.violations, `${url}: ${JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html) })))}`).toEqual([]);
    }
  });
}

for (const scheme of ["light", "dark"] as const) {
  test(`axe: diễn đàn (danh sách, chủ đề mới, chủ đề) và tìm kiếm (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    const ok = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
    await page.route("**/api/me", (r) => r.fulfill(ok(ME)));
    await page.route("**/api/communities/c1/categories", (r) => r.fulfill(ok([{ id: "k1", parent_id: null, slug: "chung", name: "Chung", position: 1, posting: "everyone", can_post: true }])));
    await page.route("**/api/communities/c1/topics*", (r) =>
      r.fulfill(ok({ items: [{ id: "t1", category_id: "k1", author_id: "u", author_name: "Trần Văn Bình", title: "Thảo luận về đánh giá rủi ro", status: "open", pinned: true, post_count: 2, last_post_at: "", created_at: "" }], next_cursor: null })),
    );
    await page.route("**/api/topics/t1", (r) => r.fulfill(ok({ id: "t1", community_id: "c1", category_id: "k1", author_id: "u", author_name: "Trần Văn Bình", title: "Thảo luận về đánh giá rủi ro", status: "open", pinned: true, post_count: 2, created_at: "" })));
    await page.route("**/api/topics/t1/my-state", (r) => r.fulfill(ok({ bookmarked: true, liked_post_ids: ["p1"] })));
    await page.route("**/api/topics/t1/posts*", (r) =>
      r.fulfill(ok({ next_after: null, items: [
        { id: "p1", topic_id: "t1", post_number: 1, reply_to_post_number: null, author_id: "u", author_name: "Trần Văn Bình", body_html: "<p>Nên ưu tiên <strong>tài sản thông tin</strong>.</p>", status: "visible", like_count: 2, created_at: "", updated_at: "" },
        { id: "p2", topic_id: "t1", post_number: 2, reply_to_post_number: 1, author_id: "u2", author_name: "Lê Thị Cúc", body_html: "<p>Đồng ý.</p>", status: "visible", like_count: 0, created_at: "", updated_at: "" },
      ] })),
    );
    await page.route("**/api/search*", (r) =>
      r.fulfill(ok({ offset: 0, has_more: false, items: [
        { kind: "question", id: "q1", community_id: "c1", question_id: "q1", topic_id: null, post_number: null, title: "Kiểm toán nội bộ", title_html: "<mark>Kiểm</mark> <mark>toán</mark> nội bộ", snippet_html: "…cần <mark>kiểm</mark> tra…", rank: 1, created_at: "" },
      ] })),
    );
    for (const [url, ready] of [["/c/c1/forum", "Thảo luận về đánh giá rủi ro"], ["/c/c1/forum/new", "Chủ đề mới"], ["/t/t1", "Nên ưu tiên"], ["/search?q=kiem%20toan&c=c1", "Câu hỏi"]] as const) {
      await page.goto(url);
      await expect(page.getByText(ready).first()).toBeVisible();
      await page.waitForLoadState("networkidle");
      const r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
      expect(r.violations, `${url}: ${JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html) })))}`).toEqual([]);
    }
  });
}

for (const scheme of ["light", "dark"] as const) {
  test(`axe: thông báo, chuông ở header, điều khiển theo dõi (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    const ok = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
    await page.route("**/api/me", (r) => r.fulfill(ok(ME)));
    await page.route("**/api/unread", (r) => r.fulfill(ok([{ community_id: "c1", notifications: 2, messages: 0 }])));
    await page.route("**/api/notifications?*", (r) =>
      r.fulfill(ok({ unread_count: 2, next_before: null, items: [
        { id: 2, type: "answer", community_id: "c1", actor_name: "Trần Văn Bình", object_kind: "question", object_id: "q1", title: "Kiểm toán nội bộ", count: 3, read: false, created_at: "" },
        { id: 1, type: "accepted", community_id: "c1", actor_name: null, object_kind: "question", object_id: "q1", title: "Đánh giá rủi ro", count: 1, read: true, created_at: "" },
      ] })),
    );
    await page.route("**/api/topics/t1", (r) => r.fulfill(ok({ id: "t1", community_id: "c1", category_id: "k1", author_id: "u", author_name: "Trần Văn Bình", title: "Thảo luận về đánh giá rủi ro", status: "open", pinned: false, post_count: 1, created_at: "" })));
    await page.route("**/api/topics/t1/my-state", (r) => r.fulfill(ok({ bookmarked: false, liked_post_ids: [] })));
    await page.route("**/api/topics/t1/posts*", (r) => r.fulfill(ok({ next_after: null, items: [] })));
    await page.route("**/api/watches/topic/t1", (r) => r.fulfill(ok({ level: "regular" })));
    await page.goto("/notifications");
    await expect(page.getByText(/và 2 hoạt động khác/)).toBeVisible();
    await expect(page.getByRole("link", { name: "Thông báo, 2 chưa đọc" })).toBeVisible();
    for (const url of ["/notifications", "/t/t1"]) {
      await page.goto(url);
      await expect(page.getByRole("link", { name: /Thông báo/ }).first()).toBeVisible();
      if (url === "/t/t1") await expect(page.getByRole("combobox", { name: "Thông báo", exact: true })).toBeVisible();
      await page.waitForLoadState("networkidle");
      const r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
      expect(r.violations, `${url}: ${JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html) })))}`).toEqual([]);
    }
  });
}

for (const scheme of ["light", "dark"] as const) {
  test(`axe: kiểm duyệt (hàng đợi, nhật ký) và biểu mẫu báo cáo (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    const ok = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
    await page.route("**/api/me", (r) => r.fulfill(ok(ME)));
    await page.route("**/api/unread", (r) => r.fulfill(ok([])));
    await page.route("**/api/communities/c1/review-queue*", (r) =>
      r.fulfill(ok({ next_before: null, items: [
        { id: 7, attachments: [], kind: "flag", target_kind: "question", target_id: "q1", object_kind: "question", object_id: "q1", status: "pending", flag_count: 3, reasons: ["Quảng cáo", "Spam"], snapshot: "Nội dung lúc báo cáo", current_excerpt: "Nội dung đã sửa", current_status: "hidden", author_name: "Nguyễn Văn An", created_at: "" },
        { id: 8, attachments: [], kind: "pre_moderation", target_kind: "answer", target_id: "a1", object_kind: "question", object_id: "q1", status: "pending", flag_count: 0, reasons: [], snapshot: null, current_excerpt: "Câu trả lời chờ duyệt", current_status: "pending", author_name: "Lê Thị Cúc", created_at: "" },
      ] })),
    );
    await page.route("**/api/communities/c1/modlog*", (r) =>
      r.fulfill(ok({ next_before: null, items: [{ id: 1, actor_name: null, kind: "hide", target_kind: "question", target_id: "q1", reason: "Tự động ẩn: đủ số báo cáo", is_revert: false, created_at: "2026-01-02T03:04:05Z" }] })),
    );
    await page.goto("/c/c1/moderation");
    await expect(page.getByText("Nội dung đã sửa")).toBeVisible();
    await page.waitForLoadState("networkidle");
    let r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
    expect(r.violations, JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html) })))).toEqual([]);
    await page.getByRole("button", { name: "Nhật ký" }).click();
    await expect(page.getByText("Hệ thống")).toBeVisible();
    await page.mouse.move(0, 0);
    await page.waitForTimeout(400); // chờ hết transition màu của nút trước khi đo tương phản
    r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
    expect(r.violations, JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html) })))).toEqual([]);
    // Biểu mẫu báo cáo mở ra trong trang chủ đề.
    await page.route("**/api/topics/t1", (r) => r.fulfill(ok({ id: "t1", community_id: "c1", category_id: "k1", author_id: "u", author_name: "Trần Văn Bình", title: "Thảo luận về đánh giá rủi ro", status: "open", pinned: false, post_count: 1, created_at: "" })));
    await page.route("**/api/topics/t1/my-state", (r) => r.fulfill(ok({ bookmarked: false, liked_post_ids: [] })));
    await page.route("**/api/watches/topic/t1", (r) => r.fulfill(ok({ level: "regular" })));
    await page.route("**/api/topics/t1/posts*", (r) => r.fulfill(ok({ next_after: null, items: [{ id: "p1", topic_id: "t1", post_number: 1, reply_to_post_number: null, author_id: "u", author_name: "Trần Văn Bình", body_html: "<p>Nên ưu tiên tài sản.</p>", status: "visible", like_count: 0, created_at: "", updated_at: "" }] })));
    await page.goto("/t/t1");
    await page.getByRole("button", { name: "Báo cáo" }).click();
    await expect(page.getByLabel("Lý do báo cáo")).toBeVisible();
    r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
    expect(r.violations, JSON.stringify(r.violations.map((v) => ({ id: v.id, nodes: v.nodes.map((n) => n.html) })))).toEqual([]);
  });
}
