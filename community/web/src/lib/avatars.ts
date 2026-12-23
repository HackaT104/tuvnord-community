import { useSyncExternalStore } from "react";

/** 24 ảnh dựng sẵn của UI kit (nhân vật hư cấu). Khóa là "01"…"24". */
const files = import.meta.glob<string>("../assets/avatars/*.webp", { eager: true, import: "default" });
export const AVATARS: readonly { key: string; url: string }[] = Object.entries(files)
  .map(([path, url]) => ({ key: /(\d+)\.webp$/.exec(path)?.[1] ?? path, url }))
  .sort((a, b) => a.key.localeCompare(b.key));

/**
 * Máy chủ chưa có chỗ lưu ảnh đại diện, nên lựa chọn chỉ nằm ở trình duyệt này: người khác vẫn thấy chữ tắt.
 * Khi có API thì chỉ cần thay hai hàm đọc/ghi dưới đây.
 */
const slot = (user: string) => `avatar:${user}`;
const subs = new Set<() => void>();
const read = (user: string) => { try { return localStorage.getItem(slot(user)); } catch { return null; } };
function subscribe(f: () => void) {
  subs.add(f);
  window.addEventListener("storage", f);
  return () => { subs.delete(f); window.removeEventListener("storage", f); };
}

/** false nếu trình duyệt không cho lưu. */
export function saveAvatar(user: string, key: string | null): boolean {
  try { if (key) localStorage.setItem(slot(user), key); else localStorage.removeItem(slot(user)); } catch { return false; }
  subs.forEach((f) => f());
  return true;
}
/** Khóa đã chọn; null nếu chưa chọn hoặc ảnh không còn trong bộ. */
export function useAvatar(user: string): { key: string; url: string } | null {
  const key = useSyncExternalStore(subscribe, () => read(user));
  return AVATARS.find((a) => a.key === key) ?? null;
}
