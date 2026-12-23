import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Split } from "@/components/Split";
import { AskPage } from "./CommunityPage";
import { QuestionPage } from "./QuestionPage";

const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status });
const NO_RAIL = { hot: [], tags: [], contributors: [], stats: { questions: 2, topics: 1, replies: 3 } };
afterEach(() => vi.unstubAllGlobals());

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route element={<Split />}><Route path="/c/:id" element={null} /></Route>
        <Route path="/c/:id/ask" element={<AskPage />} />
        <Route path="/q/:id" element={<QuestionPage />} />
      </Routes>
    </MemoryRouter>,
  );
}

describe("trang cộng đồng", () => {
  it("tiêu đề chứa HTML được hiển thị như văn bản, không được thực thi", async () => {
    vi.stubGlobal("fetch", vi.fn(async (u: string) => json(u.includes("/highlights") ? NO_RAIL : u.endsWith("/tags") ? [] : { items: [{ id: "q1", author_id: "u", author_name: "An", title: "<img src=x onerror=alert(1)> Tiêu đề", status: "open", score: 0, answer_count: 2, has_accepted_answer: false, tags: [{ slug: "iso", name: "ISO 27001" }], last_activity_at: "", created_at: "" }], next_cursor: null })));
    const { container } = renderAt("/c/c1");
    expect(await screen.findByText(/<img src=x onerror=alert\(1\)> Tiêu đề/)).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByLabelText("Thống kê")).toHaveTextContent("2 trả lời");
  });
  it("404 ⇒ thông báo không tìm thấy; trạng thái rỗng có lời mời", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => json({ message: "x" }, 404)));
    renderAt("/c/c1");
    expect(await screen.findByRole("alert")).toHaveTextContent("Không tìm thấy cộng đồng");
  });
  it("trạng thái rỗng", async () => {
    vi.stubGlobal("fetch", vi.fn(async (u: string) => json(u.includes("/highlights") ? NO_RAIL : u.endsWith("/tags") ? [] : { items: [], next_cursor: null })));
    renderAt("/c/c1");
    expect(await screen.findByText(/Chưa có câu hỏi nào/)).toBeInTheDocument();
  });
});

describe("đặt câu hỏi", () => {
  it("gửi kèm Idempotency-Key và hiện lỗi 403/429 bằng tiếng Việt", async () => {
    const f = vi.fn(async (_u: string, i?: RequestInit) => (i?.method === "POST" ? json({ message: "x" }, 429) : json([{ id: "t1", slug: "iso", name: "ISO 27001" }])));
    vi.stubGlobal("fetch", f);
    renderAt("/c/c1/ask");
    await userEvent.type(screen.getByLabelText(/^Tiêu đề/), "Tiêu đề hợp lệ");
    await userEvent.type(screen.getByLabelText(/Nội dung/), "nội dung");
    await userEvent.click(screen.getByRole("button", { name: "Đăng câu hỏi" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("quá nhanh");
    const posts = () => f.mock.calls.filter((c) => (c[1] as RequestInit | undefined)?.method === "POST") as unknown as [string, RequestInit][];
    const init = posts()[0][1];
    expect((init.headers as Record<string, string>)["idempotency-key"]).toMatch(/^[0-9a-f-]{36}$/);
    await userEvent.click(screen.getByRole("button", { name: "Đăng câu hỏi" }));
    const init2 = posts()[1][1];
    expect((init2.headers as Record<string, string>)["idempotency-key"]).toBe((init.headers as Record<string, string>)["idempotency-key"]);
  });
});

describe("trang câu hỏi", () => {
  it("hiển thị body_html đã sanitize, bình luận là văn bản thuần, ẩn form khi câu hỏi đóng", async () => {
    vi.stubGlobal("fetch", vi.fn(async (u: string) => {
      if (u.endsWith("/answers")) return json([{ id: "a1", question_id: "q1", author_id: "u", author_name: "Bình", body_html: "<p>Trả <strong>lời</strong></p>", status: "visible", score: 0, created_at: "", updated_at: "" }]);
      if (u.endsWith("/my-votes")) return json({ question: 0, answers: { a1: 1 } });
      if (u === "/api/me") return json({ id: "u", display_name: "An", role: "learner" });
      if (u.includes("/comments")) return json([{ id: "c1", author_id: "u", author_name: "Mod", body: "<b>không đậm</b>", status: "visible", created_at: "" }]);
      return json({ id: "q1", community_id: "c1", author_id: "u", author_name: "An", title: "Câu hỏi?", body_html: "<p>Nội dung</p>", status: "closed", score: 0, answer_count: 1, accepted_answer_id: "a1", tags: [], created_at: "", updated_at: "" });
    }));
    const { container } = renderAt("/q/q1");
    expect(await screen.findByRole("heading", { level: 1, name: "Câu hỏi?" })).toBeInTheDocument();
    expect(container.querySelector(".prose-content strong")).toHaveTextContent("lời");
    expect((await screen.findAllByText(/<b>không đậm<\/b>/)).length).toBe(2);
    expect(container.querySelector("b")).toBeNull();
    expect(screen.queryByRole("button", { name: "Đăng trả lời" })).toBeNull();
    expect(screen.getByText(/Đáp án được chấp nhận/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Hữu ích, câu trả lời này" })).toHaveAttribute("aria-pressed", "true");
    // Người dùng "u" là tác giả câu hỏi ⇒ thấy nút bỏ chấp nhận.
    expect(screen.getByRole("button", { name: "Bỏ chấp nhận" })).toBeInTheDocument();
  });
  it("bấm vote gửi PUT và cập nhật điểm; 403 hiện thông báo", async () => {
    let status = 200;
    const f = vi.fn(async (u: string, init?: RequestInit) => {
      if (init?.method === "PUT") return status === 200 ? json({ score: 1, my_vote: 1 }) : json({ message: "x" }, status);
      if (u.endsWith("/answers")) return json([]);
      if (u.endsWith("/my-votes")) return json({ question: 0, answers: {} });
      if (u === "/api/me") return json({ id: "other", display_name: "C", role: "learner" });
      if (u.includes("/comments")) return json([]);
      return json({ id: "q1", community_id: "c1", author_id: "u", author_name: "An", title: "Câu hỏi?", body_html: "<p>n</p>", status: "open", score: 0, answer_count: 0, accepted_answer_id: null, tags: [], created_at: "", updated_at: "" });
    });
    vi.stubGlobal("fetch", f);
    renderAt("/q/q1");
    await userEvent.click(await screen.findByRole("button", { name: "Hữu ích, câu hỏi này" }));
    expect(await screen.findByLabelText("Điểm")).toHaveTextContent("1");
    const put = f.mock.calls.find((c) => (c[1] as RequestInit | undefined)?.method === "PUT") as unknown as [string, RequestInit];
    expect(put[0]).toBe("/api/questions/q1/vote");
    expect(JSON.parse(put[1].body as string)).toEqual({ value: 1 });
    expect(screen.queryByRole("button", { name: /Chấp nhận đáp án/ })).toBeNull();
    status = 403;
    await userEvent.click(screen.getByRole("button", { name: "Hữu ích, câu hỏi này" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("không thể vote");
  });
});
