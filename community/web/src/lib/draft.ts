import { useCallback, useEffect, useRef, useState } from "react";

/**
 * Bản nháp lưu cục bộ trong trình duyệt (localStorage), không gửi lên máy chủ.
 * Lưu sau 600 ms ngừng gõ; xóa khi gửi thành công. Lỗi storage (chế độ riêng tư, đầy) được bỏ qua.
 */
export function useDraft(key: string): { value: string; set: (v: string) => void; clear: () => void; savedAt: Date | null } {
  const [value, setValue] = useState(() => {
    try { return localStorage.getItem(key) ?? ""; } catch { return ""; }
  });
  const [savedAt, setSavedAt] = useState<Date | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const set = useCallback((v: string) => {
    setValue(v);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      try {
        if (v) { localStorage.setItem(key, v); setSavedAt(new Date()); } else localStorage.removeItem(key);
      } catch { /* bỏ qua */ }
    }, 600);
  }, [key]);
  const clear = useCallback(() => {
    clearTimeout(timer.current);
    setValue("");
    setSavedAt(null);
    try { localStorage.removeItem(key); } catch { /* bỏ qua */ }
  }, [key]);
  return { value, set, clear, savedAt };
}
