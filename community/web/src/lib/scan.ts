import { useEffect, useState } from "react";
import type { components } from "./api-types";
import { call } from "./api";

type State = components["schemas"]["ScanState"];
export type Scan = string;

/** Câu hiện cạnh tệp; "" = tải được bình thường. */
export function scanText(s: Scan | undefined): string {
  switch (s) {
    case "clean": case undefined: return "";
    case "pending": return "Đang kiểm tra an toàn, chưa tải được";
    case "infected": return "Đã chặn: phát hiện virus";
    case "encrypted": return "Đã chặn: PDF có mật khẩu nên không kiểm tra được";
    default: return "Đã chặn: không kiểm tra được tệp này";
  }
}

// Một chỗ hỏi chung cho cả trang: gộp các tệp vào một yêu cầu, và chỉ hỏi lại những tệp đang chờ.
const known = new Map<string, Scan>();
const wanted = new Map<string, Set<() => void>>();
let timer: ReturnType<typeof setTimeout> | undefined;
let rounds = 0;

const open = () => [...wanted.keys()].filter((id) => { const s = known.get(id); return s === undefined || s === "pending"; });

function plan(ms: number) {
  clearTimeout(timer);
  timer = setTimeout(() => void ask(), ms);
}

async function ask() {
  const all = open();
  if (all.length === 0) return;
  if (!document.hidden) {
    for (let i = 0; i < all.length; i += 50) {
      const r = await call<State[]>("GET", `/api/attachments/scan?ids=${all.slice(i, i + 50).join(",")}`);
      if (!r.ok) continue;
      for (const { id, scan } of r.data) {
        if (known.get(id) === scan) continue;
        known.set(id, scan);
        wanted.get(id)?.forEach((f) => f());
      }
    }
    rounds++;
  }
  // Thường xong trong một phút; lâu hơn thì hỏi thưa dần.
  if (open().length > 0) plan(rounds < 12 ? 5_000 : 30_000);
}

export function watchScan(id: string, changed: () => void): () => void {
  const set = wanted.get(id) ?? new Set();
  set.add(changed);
  wanted.set(id, set);
  const s = known.get(id);
  if (s === undefined || s === "pending") { rounds = 0; plan(50); }
  return () => { set.delete(changed); if (set.size === 0) wanted.delete(id); };
}
export const scanOf = (id: string) => known.get(id);

export function useScan(id: string | null): Scan | undefined {
  const [, tick] = useState(0);
  useEffect(() => (id ? watchScan(id, () => tick((n) => n + 1)) : undefined), [id]);
  return id ? known.get(id) : undefined;
}
