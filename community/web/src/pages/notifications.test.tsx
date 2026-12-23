import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NotificationsPage, describe as text } from "./NotificationsPage";
import { WatchControl } from "./WatchControl";

const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status });
afterEach(() => vi.unstubAllGlobals());
const n = (id: number, extra: object = {}) => ({ id, type: "answer", community_id: "c", actor_name: "Bình", object_kind: "question", object_id: "q1", title: "Kiểm toán <b>nội bộ</b>", count: 1, read: false, created_at: "", ...extra });

describe("thông báo", () => {
  it("mô tả bằng văn bản thuần (không diễn giải HTML) và gộp số lượng", async () => {
    const f = vi.fn(async () => json({ items: [n(2, { count: 3 }), n(1, { type: "accepted", read: true })], unread_count: 1, next_before: null }));
    vi.stubGlobal("fetch", f);
    const { container } = render(<MemoryRouter><NotificationsPage /></MemoryRouter>);
    expect(await screen.findByText(/và 2 hoạt động khác/)).toBeInTheDocument();
    expect(screen.getAllByText(/<b>nội bộ<\/b>/, { exact: false }).length).toBe(2);
    expect(container.querySelector("b")).toBeNull();
    expect(text(n(1, { type: "mention" }) as never)).toContain("đã nhắc đến bạn");
  });
  it("chỉ chưa đọc gửi unread=true; đọc-tất-cả gửi POST rồi tải lại; trống ⇒ thông điệp rỗng", async () => {
    const f = vi.fn(async (u: string, init?: RequestInit) => {
      if (init?.method === "POST") return json({ updated: 1 });
      return json({ items: u.includes("unread=true") ? [] : [n(1)], unread_count: 0, next_before: null });
    });
    vi.stubGlobal("fetch", f);
    render(<MemoryRouter><NotificationsPage /></MemoryRouter>);
    await screen.findByText(/đã trả lời câu hỏi của bạn/);
    await userEvent.click(screen.getByLabelText("Chỉ chưa đọc"));
    expect(await screen.findByText("Không có thông báo mới.")).toBeInTheDocument();
    expect((f.mock.calls as unknown as string[][]).some((c) => c[0].includes("unread=true"))).toBe(true);
    await userEvent.click(screen.getByRole("button", { name: "Đánh dấu tất cả đã đọc" }));
    expect((f.mock.calls as unknown as [string, RequestInit?][]).some((c) => c[0].endsWith("/read-all") && c[1]?.method === "POST")).toBe(true);
  });
  it("lỗi ⇒ báo lỗi, không crash", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => json({ message: "x" }, 500)));
    render(<MemoryRouter><NotificationsPage /></MemoryRouter>);
    expect(await screen.findByRole("alert")).toHaveTextContent("Không thể tải thông báo");
  });
});

describe("mức theo dõi", () => {
  it("đổi mức gửi PUT; lỗi ⇒ hoàn lại và báo", async () => {
    let fail = false;
    const f = vi.fn(async (_u: string, init?: RequestInit) => (init?.method === "PUT" ? (fail ? json({ message: "x" }, 404) : json({ level: "watching" })) : json({ level: "regular" })));
    vi.stubGlobal("fetch", f);
    render(<WatchControl kind="question" id="q1" />);
    const sel = await screen.findByLabelText("Thông báo");
    await userEvent.selectOptions(sel, "watching");
    expect((f.mock.calls as unknown as [string, RequestInit?][]).some((c) => c[0] === "/api/watches/question/q1" && c[1]?.method === "PUT" && String(c[1].body).includes("watching"))).toBe(true);
    fail = true;
    await userEvent.selectOptions(sel, "muted");
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(sel).toHaveValue("watching");
  });
  it("404 khi tải ⇒ không hiện điều khiển", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => json({ message: "x" }, 404)));
    const { container } = render(<WatchControl kind="topic" id="t" />);
    await new Promise((r) => setTimeout(r, 20));
    expect(container).toBeEmptyDOMElement();
  });
});
