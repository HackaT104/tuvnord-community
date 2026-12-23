/** API trả dạng text của PostgreSQL ("2026-01-02 03:04:05.678901+00"), không phải ISO: Safari/Firefox không đảm bảo đọc được ⇒ chuẩn hóa. */
export function parseTime(s: string): Date {
  const m = /^(\d{4}-\d\d-\d\d)[ T](\d\d:\d\d:\d\d)(\.\d+)?([+-]\d\d)(?::?(\d\d))?$/.exec(s);
  return new Date(m ? `${m[1]}T${m[2]}${(m[3] ?? "").slice(0, 4)}${m[4]}:${m[5] ?? "00"}` : s);
}

/** Thời gian tương đối bằng tiếng Việt; `now` truyền vào để test xác định. */
export function relativeTime(iso: string, now: number = Date.now()): string {
  const t = parseTime(iso).getTime();
  if (Number.isNaN(t)) return "";
  const s = Math.max(0, Math.round((now - t) / 1000));
  if (s < 60) return "vừa xong";
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} phút trước`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h} giờ trước`;
  const d = Math.floor(h / 24);
  if (d < 30) return `${d} ngày trước`;
  const mo = Math.floor(d / 30);
  if (mo < 12) return `${mo} tháng trước`;
  return `${Math.floor(mo / 12)} năm trước`;
}
