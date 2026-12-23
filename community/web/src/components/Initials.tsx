/** Tông màu ổn định theo id: cùng một người/cộng đồng luôn cùng màu ở mọi nơi. Màu chỉ để trang trí, tên luôn hiện bằng chữ. */
export function tone(id: string): string {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return `tone-${h % 6}`;
}
/** Tên người lấy hai từ cuối ("Nguyễn Thị Lan" → "TL"); tên kênh, chủ đề, cộng đồng lấy hai từ đầu ("Chương 3 – Rủi ro" → "C3"). Bỏ ký hiệu như "–", "#". */
export function initials(name: string, person = true): string {
  const w = name.split(/\s+/).filter((x) => /^[\p{L}\p{N}]/u.test(x));
  return ((person ? w.slice(-2) : w.slice(0, 2)).map((x) => [...x][0]).join("") || "?").toUpperCase();
}
export function Initials({ id, name, square = false, person = !square, className = "" }: { id: string; name: string; square?: boolean; person?: boolean; className?: string }) {
  return <span aria-hidden="true" className={`flex h-10 w-10 shrink-0 items-center justify-center text-sm font-semibold tone-solid ${tone(id)} rounded-[0.7rem] ${className}`}>{initials(name, person)}</span>;
}
