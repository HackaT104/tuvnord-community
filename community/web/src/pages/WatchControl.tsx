import { useEffect, useState } from "react";
import { call } from "@/lib/api";

const LEVELS: Record<string, string> = {
  watching: "Theo dõi: báo mọi hoạt động mới",
  regular: "Bình thường: chỉ báo khi liên quan đến tôi",
  muted: "Tắt tiếng: không báo gì",
};

/** Mức theo dõi một câu hỏi / chủ đề. Lỗi tải (vd. 404) ⇒ không hiển thị gì thay vì hiện điều khiển hỏng. */
export function WatchControl({ kind, id }: { kind: "question" | "topic"; id: string }) {
  const [level, setLevel] = useState<string | null>(null);
  const [err, setErr] = useState(false);
  useEffect(() => {
    const ctl = new AbortController();
    void call<{ level: string }>("GET", `/api/watches/${kind}/${id}`, undefined, { signal: ctl.signal }).then((r) => {
      if (!ctl.signal.aborted && r.ok) setLevel(r.data.level);
    });
    return () => ctl.abort();
  }, [kind, id]);
  if (level === null) return null;
  const change = (next: string) => {
    const prev = level;
    setLevel(next);
    setErr(false);
    void call<{ level: string }>("PUT", `/api/watches/${kind}/${id}`, { level: next }).then((r) => {
      if (!r.ok) {
        setLevel(prev);
        setErr(true);
      }
    });
  };
  return (
    <div className="mt-2 min-w-0 max-w-full text-sm">
      <label htmlFor={`watch-${id}`} className="mr-2 text-muted">Thông báo</label>
      <select id={`watch-${id}`} value={level} onChange={(e) => change(e.target.value)} className="max-w-full rounded-xl border border-border-strong bg-surface p-1">
        {Object.entries(LEVELS).map(([v, l]) => <option key={v} value={v}>{l}</option>)}
      </select>
      {err && <span role="alert" className="ml-2 text-danger">Không lưu được thiết lập.</span>}
    </div>
  );
}
