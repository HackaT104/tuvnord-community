import { useState } from "react";
import { Button } from "@/components/ui/button";
import { call } from "@/lib/api";

/** Báo cáo nội dung (kể cả tin chat, theo uid). Server idempotent theo người báo cáo. */
export function ReportButton({ kind, id }: { kind: "question" | "answer" | "post" | "topic" | "comment" | "chat_message"; id: string }) {
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState("");
  const [state, setState] = useState<"idle" | "sending" | "done" | "error">("idle");
  const [msg, setMsg] = useState("");
  if (state === "done") return <span role="status" className="text-sm text-muted">Đã gửi báo cáo. Cảm ơn bạn.</span>;
  if (!open) return <Button type="button" variant="secondary" onClick={() => setOpen(true)}>Báo cáo</Button>;
  const send = () => {
    setState("sending");
    void call("POST", `/api/flags/${kind}/${id}`, { reason }).then((r) => {
      if (r.ok) setState("done");
      else { setState("error"); setMsg(r.status === 403 ? "Bạn không thể báo cáo nội dung này." : r.status === 422 ? "Lý do cần 3–500 ký tự." : "Không gửi được báo cáo."); }
    });
  };
  return (
    <form className="mt-2 grid gap-2" onSubmit={(e) => { e.preventDefault(); send(); }}>
      <label htmlFor={`rp-${id}`} className="text-sm">Lý do báo cáo</label>
      <textarea id={`rp-${id}`} value={reason} maxLength={500} rows={2} onChange={(e) => setReason(e.target.value)} className="rounded-xl border border-border-strong bg-surface p-2" />
      <div className="flex gap-2">
        <Button type="submit" disabled={state === "sending"}>Gửi báo cáo</Button>
        <Button type="button" variant="secondary" onClick={() => { setOpen(false); setState("idle"); }}>Hủy</Button>
      </div>
      {state === "error" && <p role="alert" className="text-sm text-danger">{msg}</p>}
    </form>
  );
}
