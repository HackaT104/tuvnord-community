import { render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "./App";

function mockFetch(status: number, body?: unknown, communities: unknown = []) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) =>
      url === "/api/unread" ? new Response("[]", { status: 200 })
        : url === "/api/communities"
        ? new Response(JSON.stringify(communities), { status: 200 })
        : url.startsWith("/api/feed") ? new Response("{}", { status: 500 })
        : new Response(body ? JSON.stringify(body) : null, { status }),
    ),
  );
}
afterEach(() => vi.unstubAllGlobals());

describe("App", () => {
  it("hiển thị nút đăng nhập khi chưa có phiên (401)", async () => {
    mockFetch(401);
    render(<App />);
    expect(await screen.findByRole("link", { name: /Đăng nhập bằng tài khoản LMS/ })).toHaveAttribute("href", "/auth/login");
  });
  it("hiển thị tên (có dấu) khi đã đăng nhập", async () => {
    mockFetch(200, { id: "1", display_name: "Nguyễn Thị Ánh", role: "learner" });
    render(<App />);
    expect(await screen.findByLabelText("Tài khoản")).toHaveTextContent("Nguyễn Thị Ánh");
    const nav = within(screen.getByRole("navigation", { name: "Chính" })).getAllByRole("link").map((a) => [a.getAttribute("aria-label") ?? a.textContent, a.getAttribute("href")]);
    expect(nav).toEqual([["Trang chủ", "https://lms.tuvnordvn.com/"], ["Về chúng tôi", "https://lms.tuvnordvn.com/about"], ["Khóa học", "https://lms.tuvnordvn.com/courses"], ["Cộng đồng", "/"], ["Thư viện", "https://lms.tuvnordvn.com/library"]]);
    expect(screen.getByRole("link", { name: "TUV NORD Learning Community" })).toHaveAttribute("href", "/");
  });
  it("liệt kê cộng đồng của tôi với vai trò và trạng thái chỉ đọc", async () => {
    mockFetch(200, { id: "1", display_name: "An", role: "learner" }, [
      { id: "a", kind: "global", slug: "global", name: "Cộng đồng chung", role: "member", access: "full", member_count: 1204 },
      { id: "b", kind: "course", slug: "c", name: "Khóa ISO 27001", role: "moderator", access: "readonly", member_count: 1204 },
    ]);
    window.history.pushState({}, "", "/groups");
    render(<App />);
    expect((await screen.findAllByText("Cộng đồng chung")).length).toBeGreaterThan(0);
    expect(screen.getByText(/Khóa học · Điều hành viên · Chỉ đọc/)).toBeInTheDocument();
    window.history.pushState({}, "", "/");
  });
  it("hiển thị lỗi khi máy chủ lỗi", async () => {
    mockFetch(500);
    render(<App />);
    expect(await screen.findByRole("alert")).toHaveTextContent("Không thể kết nối máy chủ");
  });
  it("có skip link và landmark main", async () => {
    mockFetch(401);
    render(<App />);
    expect(screen.getByRole("link", { name: /Bỏ qua đến nội dung chính/ })).toHaveAttribute("href", "#main");
    expect(screen.getByRole("main")).toBeInTheDocument();
    expect(await within(await screen.findByRole("contentinfo")).findByRole("link", { name: "Đăng nhập" })).toHaveAttribute("href", "/auth/login");
  });
});
