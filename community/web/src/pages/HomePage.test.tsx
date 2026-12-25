import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "@/App";

const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status });
const item = (id: string, extra: object = {}) => ({ kind: "question", id, community_id: "c1", community_name: "Khóa ISO", author_id: "u", author_name: "Bình", title: `Bài ${id}`, excerpt: "<b>trích</b>", tags: [], score: 1, reply_count: 2, has_accepted_answer: false, closed: false, activity_at: "", created_at: "", ...extra });
const comm = (id: string, access = "full") => ({ id, kind: "course", slug: id, name: `Khóa ${id}`, role: "member", access, member_count: 1204 });

function mock(comms: object[], feed: (u: string) => Response, extra: (u: string, i?: RequestInit) => Response | undefined = () => undefined) {
  const f = vi.fn(async (u: string, i?: RequestInit) => {
    const x = extra(u, i);
    if (x) return x;
    if (u === "/api/me") return json({ id: "u1", display_name: "Ánh", role: "learner" });
    if (u === "/api/unread") return json([]);
    if (u === "/api/communities") return json(comms);
    if (u.startsWith("/api/feed/highlights")) return json({ hot: [], tags: [{ community_id: "c1", slug: "rui-ro", name: "Rủi ro", questions: 3 }], contributors: [{ user_id: "u9", display_name: "Lê Cúc", contributions: 7 }], stats: { questions: 2, topics: 1, replies: 3 } });
    if (u.startsWith("/api/feed")) return feed(u);
    return json({ unread_count: 0 });
  });
  vi.stubGlobal("fetch", f);
  return f;
}
afterEach(() => vi.unstubAllGlobals());

describe("trang chủ", () => {
  it("bảng tin: trích đoạn là văn bản thuần, liên kết đúng loại, trang sau không lặp dòng đã có", async () => {
    mock([comm("c1")], (u) => json(u.includes("cursor=") ? { items: [item("a"), item("c")], next_cursor: null } : { items: [item("a"), item("b", { kind: "topic", closed: true })], next_cursor: "n" }));
    render(<App />);
    const list = await screen.findByRole("list", { name: "Bảng tin" });
    expect(within(list).getAllByText("<b>trích</b>")).toHaveLength(2);
    expect(within(list).getByRole("link", { name: "Bài a" })).toHaveAttribute("href", "/q/a");
    expect(within(list).getByRole("link", { name: "Bài b" })).toHaveAttribute("href", "/t/b");
    expect(within(list).getByText("Đã đóng")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Xem thêm" }));
    expect(await within(list).findByRole("link", { name: "Bài c" })).toBeInTheDocument();
    expect(within(list).getAllByRole("link", { name: "Bài a" })).toHaveLength(1);
    expect(screen.getByRole("link", { name: /Rủi ro/ })).toHaveAttribute("href", "/c/c1?tag=rui-ro");
  });
  it("lọc gửi kind và đánh dấu nút đang chọn; lỗi thì thử lại được", async () => {
    let fail = true;
    const f = mock([comm("c1")], (u) => (u.includes("kind=topic") && fail ? json({ message: "x" }, 500) : json({ items: [item("a")], next_cursor: null })));
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Thảo luận" }));
    expect(screen.getByRole("button", { name: "Thảo luận" })).toHaveAttribute("aria-pressed", "true");
    const retry = await screen.findByRole("button", { name: "Thử lại" });
    fail = false;
    await userEvent.click(retry);
    expect(await screen.findByRole("link", { name: "Bài a" })).toBeInTheDocument();
    expect(f.mock.calls.filter((c) => c[0] === "/api/feed?kind=topic")).toHaveLength(2);
  });
  it("ô soạn: mở tại chỗ, chỉ cộng đồng còn quyền đăng; đổi loại bài không mất chữ; đăng đúng nơi rồi mở bài", async () => {
    localStorage.clear();
    const f = mock([comm("c1", "readonly"), comm("c2"), comm("c3")], () => json({ items: [], next_cursor: null }), (u, i) =>
      i?.method === "POST" ? json({ id: "t9" }) : u.endsWith("/categories") ? json([{ id: "k3", name: "Chung", can_post: true }]) : u.endsWith("/tags") ? json([{ id: "g", slug: "iso", name: "ISO" }]) : undefined);
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Bạn muốn hỏi hay chia sẻ điều gì?" }));
    const sel = await screen.findByLabelText("Đăng trong cộng đồng");
    expect(within(sel).getAllByRole("option").map((o) => o.textContent)).toEqual(["Khóa c2", "Khóa c3"]);
    expect(await screen.findByRole("checkbox", { name: "ISO" })).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText(/^Tiêu đề/), "Chuẩn bị đánh giá");
    await userEvent.type(screen.getByLabelText("Nội dung"), "ý chính");
    await userEvent.click(within(screen.getByRole("group", { name: "Loại bài" })).getByRole("button", { name: "Thảo luận" }));
    await userEvent.selectOptions(sel, "c3");
    expect(screen.getByLabelText(/^Tiêu đề/)).toHaveValue("Chuẩn bị đánh giá");
    await screen.findByRole("option", { name: "Chung" });
    await userEvent.click(screen.getByRole("button", { name: "Đăng chủ đề" }));
    await vi.waitFor(() => expect(window.location.pathname).toBe("/t/t9"));
    const post = f.mock.calls.find((c) => (c[1] as RequestInit | undefined)?.method === "POST") as unknown as [string, RequestInit];
    expect(post[0]).toBe("/api/categories/k3/topics");
    expect(JSON.parse(post[1].body as string)).toEqual({ title: "Chuẩn bị đánh giá", body_md: "ý chính" });
    window.history.pushState({}, "", "/");
  });
  it("công cụ định dạng bọc đúng phần chữ đang chọn", async () => {
    localStorage.clear();
    mock([comm("c1")], () => json({ items: [], next_cursor: null }));
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Đặt câu hỏi" }));
    const box = screen.getByLabelText<HTMLTextAreaElement>("Nội dung");
    await userEvent.type(box, "một hai ba");
    box.setSelectionRange(4, 7);
    fireEvent.click(screen.getByRole("button", { name: "In đậm" })); // userEvent tự quản lý vùng chọn riêng
    expect(box).toHaveValue("một **hai** ba");
  });
  it("thích ngay trên thẻ: câu hỏi gửi vote, chủ đề gửi like của bài mở đầu, cập nhật số; 403 báo lỗi tại chỗ", async () => {
    let deny = false;
    const f = mock([comm("c1")], () => json({ items: [item("a"), item("b", { kind: "topic", first_post_id: "p1", my_vote: true, score: 4 })], next_cursor: null }), (u, i) => {
      if (i?.method !== "PUT" && i?.method !== "DELETE") return undefined;
      return deny ? json({ message: "x" }, 403) : json(u.includes("/posts/") ? { like_count: 3, liked: false } : { score: 2, my_vote: 1 });
    });
    render(<App />);
    const [a, b] = [await screen.findByRole("button", { name: "Hữu ích: Bài a" }), screen.getByRole("button", { name: "Thích: Bài b" })];
    expect(b).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(a);
    await userEvent.click(b);
    expect(a).toHaveAttribute("aria-pressed", "true");
    expect(b).toHaveAttribute("aria-pressed", "false");
    expect(screen.getAllByLabelText("Điểm").map((x) => x.textContent)).toEqual(["2", "3"]);
    expect(f.mock.calls.filter((c) => ["PUT", "DELETE"].includes((c[1] as RequestInit | undefined)?.method ?? "")).map((c) => `${(c[1] as RequestInit).method} ${c[0]}`)).toEqual(["PUT /api/questions/a/vote", "DELETE /api/posts/p1/like"]);
    deny = true;
    await userEvent.click(a);
    expect(await screen.findByRole("alert")).toHaveTextContent("không thể vote");
  });
  it("mọi cộng đồng chỉ đọc ⇒ không mời đăng bài", async () => {
    mock([comm("c1", "readonly")], () => json({ items: [], next_cursor: null }));
    render(<App />);
    expect(await screen.findByText(/Chưa có hoạt động nào/)).toBeInTheDocument();
    expect(screen.queryByText("Bạn muốn hỏi hay chia sẻ điều gì?")).toBeNull();
  });
});
