import type { components } from "./api-types";
import { call, type ApiResult } from "./api";

/** Tệp đính kèm nằm ở cuối Markdown dưới dạng `![tên](attachment:UUID)`; ô soạn hiện chúng thành thẻ, không hiện cú pháp. */
export interface FileRef { id: string; name: string; image: boolean }
export type Attachment = components["schemas"]["AttachmentView"];
export const MAX_FILES = 10;
const MAX_BYTES = 5 * 1024 * 1024; // khớp máy chủ
const MAX_PIXELS = 6_000_000;
export const ACCEPT = "image/png,image/jpeg,image/webp,image/gif,application/pdf";
export const fileUrl = (id: string) => `/api/attachments/${id}`;

const REF = "!?\\[[^\\]\\n]*\\]\\(attachment:[0-9a-f-]{36}\\)";
const TAIL = new RegExp(`^(?:([\\s\\S]*?)\\n\\n)?(${REF}(?:\\n${REF})*)$`);

export function splitFiles(md: string): { text: string; files: FileRef[] } {
  const m = TAIL.exec(md);
  if (!m) return { text: md, files: [] };
  const files = m[2].split("\n").map((l) => ({ id: l.slice(-37, -1), name: l.slice(l.indexOf("[") + 1, l.lastIndexOf("](")), image: l.startsWith("!") }));
  return { text: m[1] ?? "", files };
}

export function joinFiles(text: string, files: FileRef[]): string {
  if (files.length === 0) return text;
  const refs = files.map((f) => `${f.image ? "!" : ""}[${f.name.replace(/[[\]()\\*_`<>\n]/g, " ").trim()}](attachment:${f.id})`).join("\n");
  return text ? `${text}\n\n${refs}` : refs;
}

/** Ảnh chụp bằng điện thoại thường nặng hơn 5 MB: thu nhỏ ngay trên máy người dùng thay vì từ chối. */
async function shrink(f: File): Promise<File | null> {
  try {
    const bmp = await createImageBitmap(f);
    const k = Math.min(1, Math.sqrt(MAX_PIXELS / (bmp.width * bmp.height)));
    const c = document.createElement("canvas");
    c.width = Math.round(bmp.width * k);
    c.height = Math.round(bmp.height * k);
    const ctx = c.getContext("2d");
    if (!ctx) return null;
    ctx.fillStyle = "#fff"; // JPEG không có nền trong suốt
    ctx.fillRect(0, 0, c.width, c.height);
    ctx.drawImage(bmp, 0, 0, c.width, c.height);
    bmp.close();
    const b = await new Promise<Blob | null>((ok) => c.toBlob(ok, "image/jpeg", 0.85));
    return b && b.size <= MAX_BYTES ? new File([b], f.name.replace(/\.[^.]*$/, "") + ".jpg", { type: "image/jpeg" }) : null;
  } catch { return null; }
}

export async function uploadFile(communityId: string, file: File): Promise<ApiResult<Attachment>> {
  const no = (message: string): ApiResult<Attachment> => ({ ok: false, status: 422, message });
  if (!ACCEPT.split(",").includes(file.type)) return no("Chỉ nhận ảnh PNG, JPEG, WebP, GIF hoặc tệp PDF");
  let f = file;
  if (f.size > MAX_BYTES) {
    const small = /png|jpeg|webp/.test(f.type) ? await shrink(f) : null;
    if (!small) return no("Tệp lớn hơn 5 MB");
    f = small;
  }
  try {
    const res = await fetch(`/api/communities/${communityId}/attachments?name=${encodeURIComponent(f.name)}`, {
      method: "POST", credentials: "same-origin", headers: { "content-type": "application/octet-stream" }, body: f,
    });
    if (res.ok) return { ok: true, data: (await res.json()) as Attachment };
    const msg = (await res.json().catch(() => null) as { message?: string } | null)?.message;
    return { ok: false, status: res.status, message: res.status === 403 ? "Bạn không có quyền đính kèm tệp ở đây" : res.status === 429 ? "Bạn tải tệp quá nhanh, vui lòng thử lại sau ít phút" : msg ?? "Không tải lên được" };
  } catch {
    return { ok: false, status: 0, message: "Không thể kết nối máy chủ" };
  }
}

/** Bỏ tệp chưa đăng để trả lại hạn mức; tệp đã thuộc một bài thì máy chủ giữ (404), bỏ qua. */
export const discardFile = (id: string) => void call("DELETE", fileUrl(id));
