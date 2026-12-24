import { act, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { AVATARS, resetAvatars, saveAvatar, useAvatar } from "./avatars";

const json = (b: unknown) => new Response(JSON.stringify(b), { status: 200 });
let server: Record<string, number> = {};
let gets: string[] = [];
beforeEach(() => {
  server = {}; gets = []; resetAvatars();
  vi.stubGlobal("fetch", vi.fn(async (u: string, init?: RequestInit) => {
    if (init?.method === "PUT") return json({ avatar: 5 });
    const ids = u.split("ids=")[1]!.split(",");
    gets.push(ids.join());
    return json(ids.filter((id) => server[id]).map((id) => ({ user_id: id, avatar: server[id] })));
  }));
});
afterEach(() => vi.unstubAllGlobals());

function Who({ id }: { id: string }) { return <p data-testid={id}>{useAvatar(id)?.key ?? "chữ"}</p>; }
const text = (id: string) => screen.getByTestId(id).textContent;
const back = () => act(() => { document.dispatchEvent(new Event("visibilitychange")); window.dispatchEvent(new Event("focus")); });

it("quay lại thẻ thì đọc lại ảnh của những người đang hiện, gộp một yêu cầu", async () => {
  server = { a: 3, b: 4 };
  const v = render(<><Who id="a" /><Who id="b" /><Who id="c" /></>);
  await waitFor(() => expect(text("a")).toBe("03"));
  expect(gets).toEqual(["a,b,c"]);
  v.rerender(<><Who id="a" /><Who id="c" /></>);
  server = { c: 24, b: 9 };
  back();
  expect(text("a"), "ảnh cũ còn hiện trong lúc chờ").toBe("03");
  await waitFor(() => expect(text("c")).toBe("24"));
  expect(text("a"), "đã bỏ ảnh ở nơi khác").toBe("chữ");
  expect(gets).toEqual(["a,b,c", "a,c"]);
  // Người không hiện lúc đó thì hỏi lại khi hiện ra.
  v.rerender(<Who id="b" />);
  await waitFor(() => expect(text("b")).toBe("09"));
});

it("thẻ đang ẩn thì không hỏi", async () => {
  render(<Who id="a" />);
  await waitFor(() => expect(gets.length).toBe(1));
  const hidden = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
  back();
  await new Promise((r) => setTimeout(r, 50));
  hidden.mockRestore();
  expect(gets.length).toBe(1);
});

it("câu trả lời cũ về muộn không đè ảnh vừa lưu", async () => {
  server = { a: 3 };
  render(<Who id="a" />);
  await waitFor(() => expect(text("a")).toBe("03"));
  let answer: (r: Response) => void = () => {};
  vi.mocked(fetch).mockImplementationOnce(() => new Promise((r) => { answer = r; }));
  back();
  await waitFor(() => expect(fetch).toHaveBeenCalledTimes(2));
  await act(async () => { await saveAvatar("a", "05"); });
  await act(async () => { answer(json([{ user_id: "a", avatar: 3 }])); });
  expect(text("a")).toBe("05");
});

it("số thứ tự ảnh khớp tên tệp, đủ 24", () => {
  expect(AVATARS.map((a) => a.key)).toEqual(Array.from({ length: 24 }, (_, i) => String(i + 1).padStart(2, "0")));
  for (const a of AVATARS) expect(a.url).toContain(`avatar-${a.key}`);
});
