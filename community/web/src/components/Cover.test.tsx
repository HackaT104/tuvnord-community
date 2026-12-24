import { fireEvent, render } from "@testing-library/react";
import { expect, test } from "vitest";
import { Cover } from "@/components/Initials";

const c = (cover_url?: string | null) => ({ id: "c1", name: "Khóa ISO 14001", cover_url });
const img = (r: { container: HTMLElement }) => r.container.querySelector("img")!;

test("ảnh từ LMS hiện trọn; không có thì dùng ảnh minh họa", () => {
  const r = render(<Cover community={c("/api/covers/aa")} />);
  expect(img(r)).toHaveAttribute("src", "/api/covers/aa");
  expect(img(r)).toHaveClass("object-contain", "aspect-video");
  r.rerender(<Cover community={c(null)} />);
  expect(img(r).getAttribute("src")).toContain("esg-sustainability");
});

test("ảnh không tải được thì về ảnh minh họa; ảnh mới thì thử lại", () => {
  const r = render(<Cover community={c("/api/covers/aa")} />);
  fireEvent.error(img(r));
  expect(img(r).getAttribute("src")).toContain("esg-sustainability");
  r.rerender(<Cover community={c("/api/covers/bb")} />);
  expect(img(r)).toHaveAttribute("src", "/api/covers/bb");
});
