import { useEffect, useSyncExternalStore } from "react";
import type { components } from "./api-types";
import { call, type ApiResult } from "./api";

type UserAvatar = components["schemas"]["UserAvatar"];
type Body = components["schemas"]["AvatarBody"];

/** 24 ảnh dựng sẵn của UI kit (nhân vật hư cấu). Khóa là "01"…"24". */
const files = import.meta.glob<string>("../assets/avatars/*.webp", { eager: true, import: "default" });
export const AVATARS: readonly { key: string; url: string }[] = Object.entries(files)
  .map(([path, url]) => ({ key: /(\d+)\.webp$/.exec(path)?.[1] ?? path, url }))
  .sort((a, b) => a.key.localeCompare(b.key));

// Một chỗ hỏi chung cho cả trang: gộp mọi người đang hiện vào một yêu cầu, mỗi người chỉ hỏi một lần cho tới khi tải lại trang.
const known = new Map<string, number | null>(); // null = đã hỏi, chưa chọn ảnh
const asked = new Set<string>();
const queue = new Set<string>();
const subs = new Set<() => void>();
let timer: ReturnType<typeof setTimeout> | undefined;

const changed = () => subs.forEach((f) => f());
function subscribe(f: () => void) { subs.add(f); return () => { subs.delete(f); }; }

function want(user: string) {
  if (asked.has(user)) return;
  asked.add(user);
  queue.add(user);
  timer ??= setTimeout(() => void ask(), 20);
}
async function ask() {
  timer = undefined;
  const all = [...queue];
  queue.clear();
  for (let i = 0; i < all.length; i += 50) {
    const ids = all.slice(i, i + 50);
    const r = await call<UserAvatar[]>("GET", `/api/avatars?ids=${ids.join(",")}`);
    // Hỏng thì vẫn hiện chữ tắt; lần sau có chỗ khác hiện người này sẽ hỏi lại.
    if (!r.ok || !Array.isArray(r.data)) { ids.forEach((id) => asked.delete(id)); continue; }
    const got = new Map(r.data.map((x) => [x.user_id, x.avatar]));
    // Vừa lưu trong lúc chờ thì giữ giá trị vừa lưu.
    for (const id of ids) if (!known.has(id)) known.set(id, got.get(id) ?? null);
  }
  changed();
}

export async function saveAvatar(user: string, key: string | null): Promise<ApiResult<Body>> {
  const avatar = key === null ? null : Number(key);
  const r = await call<Body>("PUT", "/api/me/avatar", { avatar } satisfies Body);
  if (r.ok) { asked.add(user); known.set(user, avatar); changed(); }
  return r;
}
/** Quên hết, dùng trong test. */
export function resetAvatars() { known.clear(); asked.clear(); queue.clear(); clearTimeout(timer); timer = undefined; }

/** null nếu chưa chọn, chưa tải xong, hoặc `user` là null (không phải người). */
export function useAvatar(user: string | null): { key: string; url: string } | null {
  useEffect(() => { if (user) want(user); }, [user]);
  const n = useSyncExternalStore(subscribe, () => (user ? known.get(user) : null));
  return (n && AVATARS.find((a) => Number(a.key) === n)) || null;
}
