import { useLayoutEffect, useRef } from "react";
import { useLocation, useNavigationType } from "react-router-dom";

/** Địa chỉ của trang ngay trước trong lịch sử, ghi vào chính mục lịch sử nên còn sau khi tải lại và không lẫn giữa các thẻ. */
export const cameFrom = () => (window.history.state as { from?: string } | null)?.from;

export function useTrail() {
  const loc = useLocation();
  const type = useNavigationType();
  const cur = useRef<{ key: string; url: string; from: string | undefined } | null>(null);
  useLayoutEffect(() => {
    const last = cur.current;
    if (last?.key === loc.key) return;
    // PUSH: trang trước là trang vừa rời. REPLACE: thay chỗ trang vừa rời nên giữ trang trước của nó. POP: đã ghi từ trước.
    const from = type === "PUSH" ? last?.url : type === "REPLACE" ? last?.from : cameFrom();
    cur.current = { key: loc.key, url: loc.pathname + loc.search, from };
    if (type !== "POP") window.history.replaceState({ ...(window.history.state as object | null), from }, "");
  }, [loc, type]);
}
