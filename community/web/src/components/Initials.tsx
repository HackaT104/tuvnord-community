import { useState } from "react";
import { useAvatar } from "@/lib/avatars";
import { coverOf } from "@/lib/covers";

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
/** Người: hình tròn (ảnh đã chọn, không thì chữ tắt). Kênh, chủ đề: hình vuông bo góc. Luôn có tên bằng chữ bên cạnh nên ẩn với trình đọc màn hình. */
export function Initials({ id, name, square = false, person = !square, className = "" }: { id: string; name: string; square?: boolean; person?: boolean; className?: string }) {
  const avatar = useAvatar(person ? id : null);
  const box = `h-10 w-10 shrink-0 ${person ? "rounded-full" : "rounded-lg"} ${className}`;
  if (avatar) return <img src={avatar.url} alt="" className={`object-cover ${box}`} />;
  return <span aria-hidden="true" className={`flex items-center justify-center text-sm font-semibold tone-solid ${tone(id)} ${box}`}>{initials(name, person)}</span>;
}
/** Ảnh bìa khóa học từ LMS, luôn hiện trọn ảnh (chữ và logo nằm trong ảnh). Chưa có hoặc không tải được thì dùng ảnh minh họa. */
export function Cover({ community, lazy = false, className = "" }: { community: { id: string; name: string; cover_url?: string | null }; lazy?: boolean; className?: string }) {
  const [failed, setFailed] = useState<string | null>(null);
  const url = community.cover_url;
  const real = !!url && url !== failed;
  return <img src={real ? url : coverOf(community)} onError={real ? () => setFailed(url) : undefined} alt="" loading={lazy ? "lazy" : undefined} className={`aspect-video ${real ? "bg-soft object-contain" : "object-cover"} ${className}`} />;
}
