import { expect, it } from "vitest";
import { initials, tone } from "./Initials";

it("chữ tắt: người lấy hai từ cuối, kênh/chủ đề lấy hai từ đầu, bỏ ký hiệu", () => {
  expect([initials("Nguyễn Thị Lan"), initials("An"), initials(""), initials("– #")]).toEqual(["TL", "A", "?", "?"]);
  expect([initials("Chương 3 – Rủi ro", false), initials("ôn thi cuối khóa", false)]).toEqual(["C3", "ÔT"]);
});
it("tông màu ổn định theo id và luôn trong sáu tông", () => {
  expect(tone("abc")).toBe(tone("abc"));
  for (let i = 0; i < 50; i++) expect(tone(`id${i}`)).toMatch(/^tone-[0-5]$/);
});
