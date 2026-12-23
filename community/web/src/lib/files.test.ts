import { describe, expect, it } from "vitest";
import { joinFiles, splitFiles } from "./files";

const f = (n: number, name: string, image = true) => ({ id: `00000000-0000-7000-8000-00000000000${n}`, name, image });

describe("tệp trong Markdown", () => {
  it("tách và ghép không làm đổi chữ đang gõ, kể cả xuống dòng cuối và ô trống", () => {
    for (const text of ["", "chào", "chào\n", "chào\n\n", "a\n\nb ![x](https://a.example)", " "]) {
      for (const files of [[], [f(1, "sơ đồ.png")], [f(1, "a.png"), f(2, "b.pdf", false)]]) {
        expect(splitFiles(joinFiles(text, files))).toEqual({ text, files });
      }
    }
  });
  it("tên có ký tự Markdown không phá cú pháp", () => {
    const md = joinFiles("x", [f(1, "a](http://evil) [b].png")]);
    expect(splitFiles(md).files).toHaveLength(1);
    expect(splitFiles(md).files[0].id).toBe(f(1, "").id);
    expect(md).not.toContain("](http");
  });
  it("tham chiếu nằm giữa bài thì để nguyên", () => {
    const md = `![a](attachment:${f(1, "").id})\n\nchữ sau`;
    expect(splitFiles(md)).toEqual({ text: md, files: [] });
  });
});
