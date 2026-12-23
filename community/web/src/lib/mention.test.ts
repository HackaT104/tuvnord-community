import { describe, expect, it } from "vitest";
import { decode, encode, matches, queryAt } from "./mention";

const id = (n: number) => `00000000-0000-7000-8000-00000000000${n}`;
const an = { id: id(1), name: "An" };
const anh = { id: id(2), name: "An Bình" };

describe("mention", () => {
  it("đổi qua lại không mất gì, kể cả tên có ký tự Markdown", () => {
    for (const picks of [[an, anh], [{ id: id(3), name: "Lê_[QA] *Vinh*" }]]) {
      const text = `Chào ${picks.map((p) => `@${p.name}`).join(", ")}!`;
      const md = encode(text, picks);
      expect(md).not.toBe(text);
      expect(decode(md)).toEqual({ text, picks });
    }
  });
  it("tên dài ưu tiên; tên là phần đầu của từ khác thì không tính; gõ tay mà không chọn thì là chữ thường", () => {
    expect(encode("@An Bình và @An, @Anh, @Mai", [an, anh])).toBe(`@[An Bình](user:${id(2)}) và @[An](user:${id(1)}), @Anh, @Mai`);
  });
  it("hai người trùng tên giữ đúng thứ tự đã chọn", () => {
    expect(encode("@An rồi @An", [an, { id: id(9), name: "An" }])).toBe(`@[An](user:${id(1)}) rồi @[An](user:${id(9)})`);
  });
  it("nhận ra phần đang gõ, bỏ qua email, tên vừa chèn và chữ đầu tiên", () => {
    const q = (t: string, picks = [] as typeof an[]) => queryAt(t, t.length, picks)?.q ?? null;
    expect([q("Nhờ @ma"), q("@Nguyễn Văn"), q("a@bc"), q("@m"), q("@An Bình ", [anh]), q("@An Bình xem", [anh])]).toEqual(["ma", "Nguyễn Văn", null, null, null, null]);
  });
  it("khớp không phân biệt dấu, theo đầu từ", () => {
    expect([matches("Đỗ Thị Mai", "do thi"), matches("Đỗ Thị Mai", "MAI"), matches("Đỗ Thị Mai", "ai")]).toEqual([true, true, false]);
  });
});
