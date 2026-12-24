import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CategoriesPage } from "./CategoriesPage";

const json = (b: unknown, status = 200) => new Response(status === 204 ? null : JSON.stringify(b), { status });
const cat = (id: string, name: string, posting = "everyone") => ({ id, parent_id: null, slug: id, name, position: 1, posting, can_post: true });
const ALL = [{ id: "g", kind: "global", name: "Cộng đồng chung", categories: [cat("k0", "Thảo luận chung")] }, { id: "c1", kind: "course", name: "Khóa ISO", categories: [cat("k1", "Thảo luận chung"), cat("k2", "Hỏi thầy")] }];
afterEach(() => vi.unstubAllGlobals());
function open(at: string, answer: (u: string, i: RequestInit) => Response) {
  const f = vi.fn(async (u: string, i?: RequestInit) => (u === "/api/categories" ? json(ALL) : answer(u, i!)));
  vi.stubGlobal("fetch", f);
  render(<MemoryRouter initialEntries={[at]}><CategoriesPage /></MemoryRouter>);
  return () => f.mock.calls.filter((c) => c[0] !== "/api/categories").map(([u, i]) => [i!.method, u, i!.body ? JSON.parse(String(i!.body)) : null]);
}

describe("quản lý chuyên mục", () => {
  it("tạo chuyên mục: gửi tên và ai được đăng, hiện ngay trong danh sách", async () => {
    const sent = open("/categories?c=c1", () => json(cat("k3", "Thông báo", "staff"), 201));
    const form = await screen.findByRole("form", { name: "Thêm chuyên mục" });
    expect(screen.getByLabelText("Cộng đồng")).toHaveValue("c1");
    await userEvent.type(within(form).getByLabelText("Tên chuyên mục"), " Thông báo ");
    await userEvent.selectOptions(within(form).getByLabelText("Ai được mở thảo luận"), "staff");
    await userEvent.click(within(form).getByRole("button", { name: "Tạo chuyên mục" }));
    expect(await screen.findByRole("status")).toHaveTextContent('Đã tạo chuyên mục "Thông báo"');
    expect(within(screen.getByRole("list", { name: "Chuyên mục" })).getAllByRole("listitem")).toHaveLength(3);
    expect(sent()).toEqual([["POST", "/api/communities/c1/categories", { name: "Thông báo", posting: "staff" }]]);
  });
  it("đổi tên: trùng tên thì báo lỗi và giữ nội dung đang gõ; lưu xong thì hiện tên mới", async () => {
    let n = 0;
    const sent = open("/categories?c=c1", () => (n++ ? json(cat("k2", "Hỏi giảng viên")) : json({ message: "x" }, 409)));
    await userEvent.click(await screen.findByRole("button", { name: "Sửa Hỏi thầy" }));
    const form = screen.getByRole("form", { name: "Sửa chuyên mục Hỏi thầy" });
    const name = within(form).getByLabelText("Tên chuyên mục");
    expect(name).toHaveFocus();
    await userEvent.clear(name);
    await userEvent.type(name, "Hỏi giảng viên");
    await userEvent.click(within(form).getByRole("button", { name: "Lưu" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("đã có chuyên mục tên đó");
    expect(name).toHaveValue("Hỏi giảng viên");
    await userEvent.click(within(form).getByRole("button", { name: "Lưu" }));
    expect(await screen.findByRole("button", { name: "Sửa Hỏi giảng viên" })).toHaveFocus();
    expect(sent()[1]).toEqual(["PATCH", "/api/categories/k2", { name: "Hỏi giảng viên", posting: "everyone" }]);
  });
  it("xóa phải xác nhận; đã có bài thì nói rõ; chuyên mục duy nhất không có nút xóa", async () => {
    let n = 0;
    const sent = open("/categories", () => (n++ ? json(null, 204) : json({ message: "x" }, 409)));
    await screen.findByRole("button", { name: "Sửa Thảo luận chung" });
    expect(screen.queryByRole("button", { name: /^Xóa/ })).toBeNull();
    await userEvent.selectOptions(screen.getByLabelText("Cộng đồng"), "c1");
    await userEvent.click(screen.getByRole("button", { name: "Xóa Hỏi thầy" }));
    expect(sent()).toEqual([]);
    await userEvent.click(screen.getByRole("button", { name: "Xóa" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("đã có bài");
    await userEvent.click(screen.getByRole("button", { name: "Xóa" }));
    expect(await screen.findByRole("status")).toHaveTextContent('Đã xóa chuyên mục "Hỏi thầy"');
    expect(screen.queryByText("Hỏi thầy")).toBeNull();
  });
  it("không quản trị nơi nào ⇒ nói rõ", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => json([])));
    render(<MemoryRouter><CategoriesPage /></MemoryRouter>);
    expect(await screen.findByRole("alert")).toHaveTextContent("không quản trị cộng đồng nào");
  });
});
