/** Mention: máy chủ dùng `@[Tên](user:UUID)`, ô soạn chỉ hiện `@Tên`. */
export interface Pick { id: string; name: string }
export const MAX_MENTIONS = 5; // máy chủ chỉ báo 5 người đầu trong một tin

const esc = (s: string) => s.replace(/[\\[\]*_`~<>]/g, "\\$&");
const LINK = /@\[((?:\\.|[^\]\\])*)\]\(user:([0-9a-f-]{36})\)/g;

export function decode(md: string): { text: string; picks: Pick[] } {
  const picks: Pick[] = [];
  const text = md.replace(LINK, (_, n: string, id: string) => {
    const name = n.replace(/\\(.)/g, "$1");
    picks.push({ id, name });
    return `@${name}`;
  });
  return { text, picks };
}

/** Đổi từng `@Tên` đã chọn về cú pháp máy chủ. Trùng tên: theo thứ tự đã chọn. `@Tên` gõ tay mà không chọn thì giữ nguyên. */
export function encode(text: string, picks: Pick[]): string {
  if (picks.length === 0) return text;
  const names = [...new Set(picks.map((p) => p.name))].sort((a, b) => b.length - a.length);
  const re = new RegExp(`@(${names.map((n) => n.replace(/[\\^$.*+?()[\]{}|/-]/g, "\\$&")).join("|")})(?![\\p{L}\\p{N}])`, "gu");
  const used = new Map<string, number>();
  return text.replace(re, (_, name: string) => {
    const same = picks.filter((p) => p.name === name);
    const i = used.get(name) ?? 0;
    used.set(name, i + 1);
    return `@[${esc(name)}](user:${same[Math.min(i, same.length - 1)].id})`;
  });
}

/** Phần đang gõ sau `@` ngay trước con trỏ (≥ 2 ký tự, tối đa 4 từ); null nếu không phải đang nhắc tên. */
export function queryAt(text: string, caret: number, picks: Pick[]): { q: string; from: number } | null {
  const m = /(?:^|[\s(])@([\p{L}\p{N}][^\s@]*(?: [^\s@]+){0,3})$/u.exec(text.slice(0, caret));
  if (!m || m[1].length < 2 || m[1].length > 40 || picks.some((p) => `${m[1]} `.startsWith(`${p.name} `))) return null;
  return { q: m[1], from: caret - m[1].length - 1 };
}

const norm = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").replace(/đ/g, "d").replace(/Đ/g, "D").toLowerCase();
/** Cùng quy tắc với máy chủ: tiền tố của một từ trong tên, không phân biệt dấu và hoa thường. */
export const matches = (name: string, q: string) => ` ${norm(name)}`.includes(` ${norm(q.trimEnd())}`);
