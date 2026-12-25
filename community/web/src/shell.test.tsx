import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "./App";

const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status });
const COMMS = [
  { id: "c1", kind: "course", slug: "iso", name: "Khóa ISO 27001", role: "member", access: "full", member_count: 1204 },
  { id: "c2", kind: "organization", slug: "abc", name: "Công ty ABC", role: "moderator", access: "full", member_count: 1204 },
];
function mock(extra: (u: string, init?: RequestInit) => Response | undefined = () => undefined) {
  const f = vi.fn(async (u: string, init?: RequestInit) => {
    const x = extra(u, init);
    if (x) return x;
    if (u === "/api/me") return json({ id: "u1", display_name: "Nguyễn Thị Ánh", role: "learner" });
    if (u === "/api/communities") return json(COMMS);
    if (u.startsWith("/api/avatars?")) return json([]);
    if (u === "/api/unread") return json([]);
    if (u.includes("/moderation-settings")) return json({ message: "x" }, 403);
    if (u.startsWith("/api/feed/highlights")) return json({ hot: [], tags: [], contributors: [], stats: { questions: 0, topics: 0, replies: 0 } });
    if (u.endsWith("/tags")) return json([{ id: "t1", slug: "iso", name: "ISO 27001" }, { id: "t2", slug: "rui-ro", name: "Rủi ro" }]);
    if (u.includes("/questions")) return json({ items: [], next_cursor: null });
    return json({}, 404);
  });
  vi.stubGlobal("fetch", f);
  return f;
}
afterEach(() => { vi.unstubAllGlobals(); window.history.pushState({}, "", "/"); });

describe("khung ứng dụng", () => {
  it("có đủ landmark: banner, navigation, main, contentinfo", async () => {
    mock();
    render(<App />);
    expect(await screen.findByRole("navigation", { name: "Chính" })).toBeInTheDocument();
    expect(screen.getByRole("banner")).toBeInTheDocument();
    expect(screen.getByRole("main")).toBeInTheDocument();
    expect(screen.getByRole("contentinfo")).toBeInTheDocument();
  });
  it("phím '/' focus ô tìm kiếm, nhưng không cướp phím khi đang gõ trong ô nhập", async () => {
    mock();
    render(<App />);
    await screen.findByRole("navigation", { name: "Chính" });
    await userEvent.keyboard("/");
    expect(screen.getByLabelText(/Tìm kiếm/)).toHaveFocus();
    await userEvent.keyboard("a/b");
    expect(screen.getByLabelText(/Tìm kiếm/)).toHaveValue("a/b");
  });
  it("thanh phụ: khu vực của cộng đồng hiện tại; ngăn 'Cộng đồng của tôi' đổi cộng đồng rồi tự đóng", async () => {
    window.history.pushState({}, "", "/c/c1/forum");
    mock();
    render(<App />);
    const bar = await screen.findByRole("navigation", { name: "Khu vực cộng đồng" });
    expect(await within(bar).findByRole("link", { name: "Diễn đàn" })).toHaveAttribute("aria-current", "page");
    expect(within(bar).queryByRole("link", { name: "Kiểm duyệt" })).toBeNull(); // người thường
    expect(within(screen.getByRole("navigation", { name: "Chính" })).getByRole("link", { name: "Cộng đồng" })).toHaveAttribute("aria-current", "true");
    const opener = screen.getByRole("button", { name: "Cộng đồng của tôi" });
    await userEvent.click(opener);
    expect(screen.getByRole("button", { name: "Đóng" })).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(opener).toHaveFocus();
    await userEvent.click(opener);
    const sheet = document.getElementById("my-sheet")!;
    expect(within(sheet).getByRole("link", { name: "Khóa ISO 27001" })).toHaveAttribute("aria-current", "true");
    await userEvent.click(within(sheet).getByRole("link", { name: "Công ty ABC" }));
    expect(window.location.pathname).toBe("/c/c2");
    expect(document.getElementById("my-sheet")).toBeNull();
  });
  it("tin mới: số trên chuông và phong thư là tổng, tên cộng đồng in đậm kèm chữ; đổi trang thì hỏi lại", async () => {
    window.history.pushState({}, "", "/groups");
    let rows = [{ community_id: "c1", notifications: 2, messages: 0 }, { community_id: "c2", notifications: 1, messages: 100 }];
    mock((u) => (u === "/api/unread" ? json(rows) : undefined));
    render(<App />);
    expect(await screen.findByRole("link", { name: "Thông báo, 3 chưa đọc" })).toHaveAttribute("href", "/notifications");
    expect(screen.getByRole("button", { name: "Tin nhắn, 100 chưa đọc" })).toBeInTheDocument();
    const list = screen.getByRole("navigation", { name: "Cộng đồng của tôi" });
    expect(within(list).getByRole("link", { name: /Công ty ABC.*có thông báo mới.*có tin nhắn mới/ })).toHaveClass("font-bold");
    rows = [];
    await userEvent.click(within(list).getByRole("link", { name: /Khóa ISO 27001.*có thông báo mới$/ }));
    await screen.findByRole("link", { name: "Thông báo" });
    expect(within(list).getByRole("link", { name: "Khóa ISO 27001" })).not.toHaveClass("font-bold");
  });
  it.each([["learner", false], ["super_admin", true], ["vai-tro-la", false]])("menu tài khoản của %s: mục của LMS, Quản trị chỉ khi có vai trò", async (role, admin) => {
    mock((u) => (u === "/api/me" ? json({ id: "u1", display_name: "Ánh", role }) : undefined));
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Tài khoản của/ }));
    const L = "https://lms.tuvnordvn.com";
    expect(within(document.getElementById("account-menu")!).getAllByRole("link").map((a) => [a.textContent, a.getAttribute("href")])).toEqual([
      ["Hồ sơ", `${L}/account`], ...(admin ? [["Quản trị", `${L}/dashboard`]] : []), ["Học tập của tôi", `${L}/my-learning`], ["Chứng nhận", `${L}/certificates`], ["Đổi ảnh đại diện", "/me/avatar"]]);
  });
  it("mở một bài rồi quay lại: danh sách còn nguyên, không tải lại", async () => {
    window.history.pushState({}, "", "/c/c1");
    const q = { id: "q1", author_id: "u2", author_name: "Bình", title: "Phạm vi ISMS", status: "open", answer_count: 0, has_accepted_answer: false, created_at: "", tags: [] };
    const f = mock((u) => (u.startsWith("/api/communities/c1/questions") ? json({ items: [q], next_cursor: null }) : u === "/api/questions/q1" ? json({ ...q, community_id: "c1", body_html: "<p>x</p>" }) : /\/(answers|comments)$/.test(u) ? json([]) : undefined));
    render(<App />);
    await userEvent.click(await screen.findByRole("link", { name: "Phạm vi ISMS" }));
    await userEvent.click(await screen.findByRole("link", { name: "← Danh sách câu hỏi" }));
    expect(await screen.findByRole("heading", { level: 1, name: /Hỏi/ })).toBeInTheDocument();
    expect(f.mock.calls.filter((c) => String(c[0]).startsWith("/api/communities/c1/questions"))).toHaveLength(1);
  });
  it("phong thư: chỉ ra cuộc trò chuyện chưa đọc ở mọi cộng đồng, bấm vào thì tới đúng cuộc đó", async () => {
    window.history.pushState({}, "", "/groups");
    const t = (id: string, community_id: string, title: string, unread: number) => ({ id, community_id, channel_id: "k1", channel_name: "Chung", title, unread, last_author: "Bình", last_excerpt: "mai học lúc 8 giờ", last_message_at: "2026-12-25T00:00:00Z" });
    let fail = true;
    mock((u) => (u === "/api/unread" ? json([{ community_id: "c2", notifications: 0, messages: 3 }]) : u === "/api/chat/inbox" ? (fail ? json({}, 500) : json([t("t9", "c2", "Lịch học", 3), t("t1", "c1", "Tài liệu", 0)])) : undefined));
    render(<App />);
    const mail = await screen.findByRole("button", { name: "Tin nhắn, 3 chưa đọc" });
    await userEvent.click(mail);
    const box = screen.getByRole("region", { name: "Tin nhắn mới" });
    fail = false;
    await userEvent.click(await within(box).findByRole("button", { name: "Thử lại" }));
    const row = within(await within(box).findByRole("list", { name: "Chưa đọc" })).getByRole("link");
    expect(row).toHaveAccessibleName(/Lịch học.*Công ty ABC · Chung.*Bình: mai học lúc 8 giờ.*3.*tin chưa đọc/);
    expect(within(within(box).getByRole("list", { name: "Gần đây" })).getByRole("link")).toHaveTextContent("Tài liệu");
    await userEvent.keyboard("{Escape}");
    expect(mail).toHaveFocus();
    expect(screen.queryByRole("region", { name: "Tin nhắn mới" })).toBeNull();
    await userEvent.click(mail);
    await userEvent.click(await screen.findByRole("link", { name: /Lịch học/ }));
    expect(window.location.pathname).toBe("/c/c2/chat/k1/t9");
    expect(screen.queryByRole("region", { name: "Tin nhắn mới" })).toBeNull();
  });
  it("không có tin chưa đọc thì nói rõ, vẫn có lối vào phòng dùng gần nhất", async () => {
    localStorage.setItem("chat:last", "c2");
    window.history.pushState({}, "", "/messages");
    mock((u) => (u === "/api/chat/inbox" ? json([]) : undefined));
    render(<App />);
    expect(await screen.findByText("Không có tin nhắn chưa đọc.")).toBeInTheDocument();
    expect(await screen.findByRole("link", { name: "Vào phòng trò chuyện" })).toHaveAttribute("href", "/c/c2/chat");
    localStorage.clear();
  });
  it("thẻ cộng đồng hiện số thành viên từ máy chủ", async () => {
    window.history.pushState({}, "", "/groups");
    mock();
    render(<App />);
    expect(await screen.findAllByText("1.204 thành viên")).toHaveLength(2);
  });
  it("trang cộng đồng: lọc theo tên không cần gõ dấu", async () => {
    window.history.pushState({}, "", "/groups");
    mock((u) => (u === "/api/communities" ? json([...COMMS, { ...COMMS[0], id: "c3", name: "Đánh giá rủi ro" }, { ...COMMS[0], id: "c4", name: "ESG" }]) : undefined));
    render(<App />);
    await userEvent.type(await screen.findByLabelText("Lọc theo tên"), "danh gia");
    expect(within(screen.getByRole("list", { name: "Các cộng đồng" })).getAllByRole("link").map((x) => x.textContent)).toEqual(["Đánh giá rủi ro"]);
  });
  it("ảnh đại diện: hiện ảnh đang lưu, chỉ gửi khi bấm Lưu, lỗi thì giữ ảnh cũ, bỏ được về chữ tắt", async () => {
    window.history.pushState({}, "", "/me/avatar");
    let fail = false;
    const puts: unknown[] = [];
    mock((u, init) => {
      if (u === "/api/avatars?ids=u1") return json([{ user_id: "u1", avatar: 3 }]);
      if (u !== "/api/me/avatar") return undefined;
      puts.push(JSON.parse(init?.body as string));
      return fail ? json({ message: "Máy chủ bận" }, 503) : json(puts.at(-1));
    });
    render(<App />);
    expect(await screen.findAllByRole("radio")).toHaveLength(24);
    const account = screen.getByLabelText("Tài khoản");
    await vi.waitFor(() => expect(screen.getByRole("radio", { name: "Ảnh số 3" })).toBeChecked());
    const old = account.querySelector("img")?.src;
    expect(old).toBeTruthy();
    const save = () => screen.getByRole("button", { name: "Lưu ảnh đại diện" });
    fail = true;
    await userEvent.click(screen.getByRole("radio", { name: "Ảnh số 7" }));
    expect(puts).toEqual([]);
    await userEvent.click(save());
    expect(await screen.findByText("Máy chủ bận")).toBeInTheDocument();
    expect(account.querySelector("img")?.src).toBe(old);
    fail = false;
    await userEvent.click(save());
    expect(await screen.findByText("Đã lưu ảnh đại diện.")).toBeInTheDocument();
    expect(account.querySelector("img")?.src).not.toBe(old);
    await userEvent.click(screen.getByRole("button", { name: "Dùng chữ tắt" }));
    await userEvent.click(save());
    await vi.waitFor(() => expect(account.querySelector("img")).toBeNull());
    expect(puts).toEqual([{ avatar: 7 }, { avatar: 7 }, { avatar: null }]);
  });
  it("đăng xuất gọi POST /api/logout", async () => {
    const f = mock((u, init) => (u === "/api/logout" && init?.method === "POST" ? new Response(null, { status: 204 }) : undefined));
    const loc = window.location;
    Object.defineProperty(window, "location", { value: { ...loc, assign: vi.fn() }, writable: true });
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Tài khoản của/ }));
    await userEvent.click(screen.getByRole("button", { name: "Đăng xuất" }));
    expect(f).toHaveBeenCalledWith("/api/logout", expect.objectContaining({ method: "POST" }));
    Object.defineProperty(window, "location", { value: loc, writable: true });
  });
  it("sau khi đổi trang, focus chuyển vào vùng nội dung", async () => {
    mock();
    render(<App />);
    await userEvent.click((await screen.findAllByRole("link", { name: "Khóa ISO 27001" }))[0]);
    expect(screen.getByRole("main")).toHaveFocus();
  });
  it("tên có dấu tiếng Việt đầy đủ hiển thị nguyên vẹn", async () => {
    mock();
    render(<App />);
    expect(await screen.findByLabelText("Tài khoản")).toHaveTextContent("Nguyễn Thị Ánh");
  });
});

describe("danh sách câu hỏi", () => {
  it("lỗi ⇒ nút Thử lại tải lại; rỗng ⇒ lời mời đặt câu hỏi", async () => {
    let fail = true;
    mock((u) => (u.includes("/questions") && fail ? json({ message: "x" }, 500) : undefined));
    window.history.pushState({}, "", "/c/c1");
    render(<App />);
    const retry = await screen.findByRole("button", { name: "Thử lại" });
    fail = false;
    await userEvent.click(retry);
    expect(await screen.findByText(/Hãy là người đầu tiên đặt câu hỏi/)).toBeInTheDocument();
  });
  it("lọc theo thẻ gửi ?tag=slug và tải lại danh sách", async () => {
    const f = mock();
    window.history.pushState({}, "", "/c/c1");
    render(<App />);
    await userEvent.selectOptions(await screen.findByLabelText("Lọc theo thẻ"), "rui-ro");
    await screen.findByText("Không có câu hỏi nào với thẻ này.");
    expect(f.mock.calls.map((c) => String(c[0]))).toContain("/api/communities/c1/questions?tag=rui-ro");
  });
});

describe("soạn câu hỏi", () => {
  it("nháp được khôi phục sau khi tải lại trang và bộ đếm ký tự cập nhật", async () => {
    localStorage.setItem("draft:q:c1:title", "Quy trình đánh giá rủi ro");
    mock();
    window.history.pushState({}, "", "/c/c1/ask");
    render(<App />);
    expect(await screen.findByLabelText(/^Tiêu đề/)).toHaveValue("Quy trình đánh giá rủi ro");
    await userEvent.type(screen.getByLabelText(/^Tiêu đề/), "!");
    expect(screen.getByText("26/150")).toBeInTheDocument();
    localStorage.clear();
  });
});
