import { useState } from "react";
import { Icon } from "@/components/Icon";
import { call, type ApiResult, type LikeResult, type VoteResult } from "@/lib/api";

const btn = "flex min-h-11 items-center gap-2 rounded-xl px-3 text-sm font-medium hover:bg-soft disabled:opacity-60 disabled:hover:bg-transparent";
export const barCls = "flex flex-wrap items-center gap-x-1 border-t border-border pt-2";

/** Vote câu hỏi/câu trả lời hoặc thích bài diễn đàn: bấm lại để hủy, lỗi hiện ngay cạnh nút. */
export function Reaction({ target, id, on, n, label, text, onDone }: { target: "questions" | "answers" | "posts"; id: string; on: boolean; n: number; label: string; text: string; onDone: (n: number, on: boolean) => void }) {
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  async function click() {
    setErr(null);
    setBusy(true);
    const r: ApiResult<{ n: number; on: boolean }> = target === "posts"
      ? await call<LikeResult>(on ? "DELETE" : "PUT", `/api/posts/${id}/like`).then((x) => (x.ok ? { ...x, data: { n: x.data.like_count, on: x.data.liked } } : x))
      : await call<VoteResult>("PUT", `/api/${target}/${id}/vote`, { value: on ? 0 : 1 }).then((x) => (x.ok ? { ...x, data: { n: x.data.score, on: x.data.my_vote === 1 } } : x));
    setBusy(false);
    if (r.ok) onDone(r.data.n, r.data.on);
    else setErr(r.status === 403 ? (target === "posts" ? "Bạn không thể thích bài này." : "Bạn không thể vote bài này.") : r.status === 429 ? "Thao tác quá nhanh." : r.message);
  }
  return (
    <span className="flex flex-wrap items-center">
      <button type="button" aria-pressed={on} aria-label={label} disabled={busy} onClick={() => void click()} className={`${btn} pr-2 ${on ? "text-primary" : ""}`}><Icon name="like" className={`h-5 w-5 ${on ? "fill-primary/20" : ""}`} />{text}</button>
      <span role="group" aria-label="Điểm" className="min-w-7 rounded-full bg-soft px-2 text-center text-xs font-semibold leading-6">{n}</span>
      {err && <span role="alert" className="ml-2 text-sm text-danger">{err}</span>}
    </span>
  );
}

export function CopyLink({ path }: { path: string }) {
  const [state, setState] = useState<"idle" | "ok" | "fail">("idle");
  const copy = async () => {
    try { await navigator.clipboard.writeText(new URL(path, window.location.origin).href); setState("ok"); } catch { setState("fail"); }
    setTimeout(() => setState("idle"), 2_500);
  };
  const text = { idle: "Sao chép liên kết", ok: "Đã sao chép", fail: "Không sao chép được" }[state];
  return (
    <button type="button" onClick={() => void copy()} className={btn}><Icon name="link" />{text}<span role="status" className="sr-only">{state === "idle" ? "" : text}</span></button>
  );
}
