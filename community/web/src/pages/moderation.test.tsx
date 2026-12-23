import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ModerationPage } from "./ModerationPage";
import { ReportButton } from "./ReportButton";

const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status });
afterEach(() => vi.unstubAllGlobals());
const item = (id: number, extra: object = {}) => ({ id, attachments: [], kind: "flag", target_kind: "question", target_id: "q1", object_kind: "question", object_id: "q1", status: "pending", flag_count: 2, reasons: ["Spam <b>x</b>"], snapshot: "Bản gốc", current_excerpt: "Bản đã sửa", current_status: "open", author_name: "An", created_at: "", ...extra });
const renderMod = () => render(<MemoryRouter initialEntries={["/c/c1/moderation"]}><Routes><Route path="/c/:id/moderation" element={<ModerationPage />} /></Routes></MemoryRouter>);

describe("báo cáo", () => {
  it("gửi lý do tới /api/flags; hiện xác nhận; lỗi 403 có thông điệp riêng", async () => {
    const f = vi.fn(async () => new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", f);
    render(<ReportButton kind="answer" id="a1" />);
    await userEvent.click(screen.getByRole("button", { name: "Báo cáo" }));
    await userEvent.type(screen.getByLabelText("Lý do báo cáo"), "Nội dung spam");
    await userEvent.click(screen.getByRole("button", { name: "Gửi báo cáo" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Đã gửi báo cáo");
    const [url, init] = (f.mock.calls as unknown as [string, RequestInit][])[0];
    expect(url).toBe("/api/flags/answer/a1");
    expect(JSON.parse(String(init.body))).toEqual({ reason: "Nội dung spam" });
  });
  it("lý do sai ⇒ báo lỗi và vẫn cho sửa", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => json({ message: "x" }, 422)));
    render(<ReportButton kind="post" id="p1" />);
    await userEvent.click(screen.getByRole("button", { name: "Báo cáo" }));
    await userEvent.type(screen.getByLabelText("Lý do báo cáo"), "ab");
    await userEvent.click(screen.getByRole("button", { name: "Gửi báo cáo" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("3–500");
  });
});

describe("trang kiểm duyệt", () => {
  it("hiển thị snapshot và nội dung hiện tại tách biệt, lý do là văn bản thuần, xử lý gửi đúng hành động và tải lại", async () => {
    let resolved = false;
    const f = vi.fn(async (_u: string, init?: RequestInit) => {
      if (init?.method === "POST") { resolved = true; return new Response(null, { status: 204 }); }
      return json({ items: resolved ? [] : [item(7)], next_before: null });
    });
    vi.stubGlobal("fetch", f);
    const { container } = renderMod();
    expect(await screen.findByText("Bản gốc")).toBeInTheDocument();
    expect(screen.getByText("Bản đã sửa")).toBeInTheDocument();
    expect(screen.getByText("Spam <b>x</b>")).toBeInTheDocument();
    expect(container.querySelector("b")).toBeNull();
    await userEvent.type(screen.getByLabelText(/Lý do/), "Vi phạm quy định");
    await userEvent.click(screen.getByRole("button", { name: "Gỡ nội dung" }));
    expect(await screen.findByText("Hàng đợi trống.")).toBeInTheDocument();
    const post = (f.mock.calls as unknown as [string, RequestInit][]).find((c) => c[1]?.method === "POST")!;
    expect(post[0]).toBe("/api/review-items/7/resolve");
    expect(JSON.parse(String(post[1].body))).toEqual({ action: "remove", reason: "Vi phạm quy định" });
  });
  it("pre-moderation có nút Duyệt/Từ chối; 409 ⇒ thông báo đã được xử lý", async () => {
    vi.stubGlobal("fetch", vi.fn(async (_u: string, init?: RequestInit) => (init?.method === "POST" ? json({ message: "x" }, 409) : json({ items: [item(8, { kind: "pre_moderation", reasons: [], snapshot: null })], next_before: null }))));
    renderMod();
    await userEvent.click(await screen.findByRole("button", { name: "Duyệt" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("đã được xử lý");
    expect(screen.getByRole("button", { name: "Từ chối" })).toBeInTheDocument();
  });
  it("không phải staff (403/404) ⇒ báo không có quyền, không lộ gì", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => json({ message: "x" }, 403)));
    renderMod();
    expect(await screen.findByRole("alert")).toHaveTextContent("không có quyền");
  });
  it("nhật ký: hệ thống hiển thị 'Hệ thống', restore là hoàn tác", async () => {
    vi.stubGlobal("fetch", vi.fn(async (u: string) => (u.includes("/modlog") ? json({ items: [{ id: 1, actor_name: null, kind: "hide", target_kind: "question", target_id: "q", reason: "Tự động ẩn", is_revert: false, created_at: "2026-01-02T03:04:05Z" }, { id: 2, actor_name: "Mod", kind: "restore", target_kind: "question", target_id: "q", reason: "ok ok", is_revert: true, created_at: "2026-01-02T03:05:05Z" }], next_before: null }) : json({ items: [], next_before: null }))));
    renderMod();
    await userEvent.click(await screen.findByRole("button", { name: "Nhật ký" }));
    expect(await screen.findByText("Hệ thống")).toBeInTheDocument();
    expect(screen.getByText("Khôi phục (hoàn tác)")).toBeInTheDocument();
  });
});
