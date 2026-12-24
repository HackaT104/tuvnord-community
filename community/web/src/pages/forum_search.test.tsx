import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Split } from "@/components/Split";
import { NewTopicPage, TopicPage } from "./ForumPages";
import { SearchPage } from "./SearchPage";

const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status });
afterEach(() => vi.unstubAllGlobals());

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route element={<Split />}><Route path="/c/:id/forum" element={null} /></Route>
        <Route path="/c/:id/forum/new" element={<NewTopicPage />} />
        <Route path="/t/:id" element={<TopicPage />} />
        <Route path="/search" element={<SearchPage />} />
      </Routes>
    </MemoryRouter>,
  );
}

const topic = { id: "t1", community_id: "c1", category_id: "k", author_id: "u", author_name: "An", title: "Chủ đề <b>thử</b>", status: "open", pinned: false, post_count: 2, created_at: "" };
const post = (n: number, extra: object = {}) => ({ id: `p${n}`, topic_id: "t1", post_number: n, reply_to_post_number: null, author_id: "u", author_name: "An", body_html: `<p>Nội dung ${n}</p>`, status: "visible", like_count: 0, created_at: "", updated_at: "", ...extra });

describe("diễn đàn", () => {
  it("danh sách: tiêu đề là văn bản thuần, topic ghim có biểu tượng, lọc theo chuyên mục gửi category_id", async () => {
    const f = vi.fn(async (u: string) => {
      if (u.includes("/highlights")) return json({ hot: [], tags: [], contributors: [], stats: { questions: 2, topics: 1, replies: 3 } });
      if (u.includes("/categories")) return json([{ id: "k1", parent_id: null, slug: "chung", name: "Chung", position: 1, posting: "everyone", can_post: true }]);
      return json({ items: [{ id: "t1", category_id: "k1", author_id: "u", author_name: "An", title: "<img src=x onerror=alert(1)> Ghim", status: "open", pinned: true, post_count: 3, last_post_at: "", created_at: "" }], next_cursor: null });
    });
    vi.stubGlobal("fetch", f);
    const { container } = renderAt("/c/c1/forum");
    expect(await screen.findByText(/<img src=x onerror=alert\(1\)> Ghim/)).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
    await userEvent.selectOptions(screen.getByLabelText("Chuyên mục"), "k1");
    expect(f.mock.calls.some((c) => String(c[0]).includes("category_id=k1"))).toBe(true);
  });
  it("chủ đề: hiển thị bài, thích gửi PUT rồi cập nhật số, đóng ⇒ ẩn form đăng", async () => {
    const f = vi.fn(async (u: string, init?: RequestInit) => {
      if (init?.method === "PUT") return json({ like_count: 1, liked: true });
      if (u.endsWith("/my-state")) return json({ bookmarked: false, liked_post_ids: [] });
      if (u.includes("/posts")) return json({ items: [post(1), post(2, { reply_to_post_number: 1 })], next_after: null });
      return json({ ...topic, status: "closed" });
    });
    vi.stubGlobal("fetch", f);
    renderAt("/t/t1");
    expect(await screen.findByText("Nội dung 1")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Chủ đề <b>thử</b>");
    expect(screen.queryByRole("button", { name: "Đăng bài" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Thích bài 1" }));
    await vi.waitFor(() => expect(screen.getAllByLabelText("Điểm")[0]).toHaveTextContent("1"));
    const put = f.mock.calls.find((c) => (c[1] as RequestInit | undefined)?.method === "PUT") as unknown as [string, RequestInit];
    expect(put[0]).toBe("/api/posts/p1/like");
  });
  it("chủ đề mở: đăng bài kèm Idempotency-Key và reply_to; 403 hiện thông báo", async () => {
    const f = vi.fn(async (u: string, init?: RequestInit) => {
      if (init?.method === "POST") return json({ message: "x" }, 403);
      if (u.endsWith("/my-state")) return json({ bookmarked: false, liked_post_ids: [] });
      if (u.includes("/posts")) return json({ items: [post(1)], next_after: null });
      return json(topic);
    });
    vi.stubGlobal("fetch", f);
    renderAt("/t/t1");
    await userEvent.click(await screen.findByRole("button", { name: "Trả lời bài này" }));
    await userEvent.type(screen.getByLabelText(/Bài viết của bạn/), "ý kiến");
    await userEvent.click(screen.getByRole("button", { name: "Đăng bài" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("không thể đăng");
    const post_ = f.mock.calls.find((c) => (c[1] as RequestInit | undefined)?.method === "POST") as unknown as [string, RequestInit];
    expect(JSON.parse(post_[1].body as string)).toEqual({ body_md: "ý kiến", reply_to_post_number: 1 });
    expect((post_[1].headers as Record<string, string>)["idempotency-key"]).toMatch(/^[0-9a-f-]{36}$/);
  });
});

describe("tìm kiếm", () => {
  it("gọi API với q và community_id, hiển thị <mark> từ server, điều hướng đúng đích", async () => {
    const f = vi.fn(async () => json({ offset: 0, has_more: false, items: [
      { kind: "answer", id: "a1", community_id: "c1", question_id: "q9", topic_id: null, post_number: null, title: "Kiểm toán", title_html: "<mark>Kiểm</mark> <mark>toán</mark>", snippet_html: "…thu thập <mark>bằng</mark> chứng…", rank: 1, created_at: "" },
      { kind: "post", id: "p1", community_id: "c1", question_id: null, topic_id: "t5", post_number: 3, title: "Diễn đàn", title_html: "Diễn đàn", snippet_html: "", rank: 1, created_at: "" },
    ] }));
    vi.stubGlobal("fetch", f);
    const { container } = renderAt("/search?q=kiem%20toan&c=c1");
    expect(await screen.findByText("Câu trả lời")).toBeInTheDocument();
    expect((f.mock.calls as unknown as string[][])[0][0]).toBe("/api/search?q=kiem%20toan&community_id=c1");
    expect(container.querySelectorAll("mark").length).toBe(3);
    const links = screen.getAllByRole("link");
    expect(links[0]).toHaveAttribute("href", "/q/q9");
    expect(links[1]).toHaveAttribute("href", "/t/t5#post-3");
  });
  it("422 ⇒ thông báo truy vấn không hợp lệ; rỗng ⇒ không gọi API; không kết quả", async () => {
    const f = vi.fn(async () => json({ message: "x" }, 422));
    vi.stubGlobal("fetch", f);
    renderAt("/search?q=a");
    expect(await screen.findByRole("alert")).toHaveTextContent("không hợp lệ");
    vi.stubGlobal("fetch", vi.fn(async () => json({ offset: 0, has_more: false, items: [] })));
    renderAt("/search?q=zzz");
    expect(await screen.findByText("Không có kết quả phù hợp.")).toBeInTheDocument();
    const g = vi.fn();
    vi.stubGlobal("fetch", g);
    renderAt("/search");
    expect(g).not.toHaveBeenCalled();
  });
});
