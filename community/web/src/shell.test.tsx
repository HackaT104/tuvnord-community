import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "./App";

const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status });
const COMMS = [
  { id: "c1", kind: "course", slug: "iso", name: "Khóa ISO 27001", role: "member", access: "full" },
  { id: "c2", kind: "organization", slug: "abc", name: "Công ty ABC", role: "moderator", access: "full" },
];
function mock(extra: (u: string, init?: RequestInit) => Response | undefined = () => undefined) {
  const f = vi.fn(async (u: string, init?: RequestInit) => {
    const x = extra(u, init);
    if (x) return x;
    if (u === "/api/me") return json({ id: "u1", display_name: "Nguyễn Thị Ánh", role: "learner" });
    if (u === "/api/communities") return json(COMMS);
    if (u.startsWith("/api/notifications/unread-count")) return json({ unread_count: 0 });
    if (u.includes("/moderation-settings")) return json({ message: "x" }, 403);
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
    expect(await screen.findByRole("navigation", { name: "Cộng đồng" })).toBeInTheDocument();
    expect(screen.getByRole("banner")).toBeInTheDocument();
    expect(screen.getByRole("main")).toBeInTheDocument();
    expect(screen.getByRole("contentinfo")).toBeInTheDocument();
  });
  it("phím '/' focus ô tìm kiếm, nhưng không cướp phím khi đang gõ trong ô nhập", async () => {
    mock();
    render(<App />);
    await screen.findByRole("navigation", { name: "Cộng đồng" });
    await userEvent.keyboard("/");
    expect(screen.getByLabelText(/Tìm kiếm/)).toHaveFocus();
    await userEvent.keyboard("a/b");
    expect(screen.getByLabelText(/Tìm kiếm/)).toHaveValue("a/b");
  });
  it("sidebar chỉ mở mục con của community hiện tại; liên kết đang chọn có aria-current", async () => {
    window.history.pushState({}, "", "/c/c1/forum");
    mock();
    render(<App />);
    const nav = await screen.findByRole("navigation", { name: "Cộng đồng" });
    expect(await within(nav).findByRole("link", { name: "Diễn đàn" })).toHaveAttribute("aria-current", "page");
    expect(within(nav).getAllByRole("link", { name: "Diễn đàn" })).toHaveLength(1);
    expect(within(nav).getByRole("link", { name: "Công ty ABC" })).toBeInTheDocument();
  });
  it("đăng xuất gọi POST /api/logout", async () => {
    const f = mock((u, init) => (u === "/api/logout" && init?.method === "POST" ? new Response(null, { status: 204 }) : undefined));
    const loc = window.location;
    Object.defineProperty(window, "location", { value: { ...loc, assign: vi.fn() }, writable: true });
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Đăng xuất" }));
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
