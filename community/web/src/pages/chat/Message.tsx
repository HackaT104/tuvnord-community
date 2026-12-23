import { useEffect, useId, useRef, useState } from "react";
import { Initials } from "@/components/Initials";
import { Button } from "@/components/ui/button";
import { call, type ChatMessage } from "@/lib/api";
import { parseTime } from "@/lib/time";
import { FileButton, FileList, useFiles } from "@/components/Files";
import { MentionInput } from "@/components/MentionInput";
import { ReportButton } from "@/pages/ReportButton";
import { ReactionBar, ReactionPicker } from "./Reactions";
import { Html } from "@/components/Html";

const TOMB: Record<string, string> = { deleted: "Tin nhắn đã được tác giả xóa", hidden: "Tin nhắn đã bị ẩn bởi điều hành viên", removed: "Tin nhắn đã bị gỡ bởi điều hành viên" };
const EDIT_MS = 15 * 60_000;
const tooOld = (at: Date) => Date.now() - at.getTime() > EDIT_MS;
export const clock = (d: Date) => d.toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" });

/** Tin của mình: bong bóng xanh nhạt bên phải. Người khác: xám nhạt bên trái. Tên và giờ ở đầu cụm; cụm nhiều tin thì thêm giờ ở tin cuối. */
export function MessageRow({ m, compact, tail, mine, me, communityId, readonly, onChanged, onReact }: {
  m: ChatMessage; compact: boolean; tail: boolean; mine: boolean; me: string; communityId: string; readonly: boolean;
  onChanged: (m: ChatMessage) => void; onReact: (emoji: string, on: boolean) => void;
}) {
  const [mode, setMode] = useState<"view" | "actions" | "edit" | "delete">("view");
  const [err, setErr] = useState<string | null>(null);
  const [expired, setExpired] = useState(false);
  const toggle = useRef<HTMLButtonElement>(null);
  const actionsId = useId();
  const at = parseTime(m.created_at);
  const tomb = TOMB[m.status];
  const canAct = !tomb && !(readonly && mine);
  const close = () => { setMode("view"); setErr(null); toggle.current?.focus(); };

  async function save(body: string) {
    const r = await call<ChatMessage>("PATCH", `/api/chat-messages/${m.uid}`, { body_md: body });
    if (r.ok) { onChanged(r.data); close(); } else setErr(r.message);
  }
  async function remove() {
    const r = await call("DELETE", `/api/chat-messages/${m.uid}`);
    if (r.ok) { setMode("view"); onChanged({ ...m, status: "deleted", body_html: "", body_md: null }); } else setErr(r.message);
  }

  async function react(emoji: string, on: boolean) {
    setErr(null);
    onReact(emoji, on);
    const r = await call(on ? "PUT" : "DELETE", `/api/chat-messages/${m.uid}/reactions/${emoji}`);
    if (!r.ok) { onReact(emoji, !on); setErr(r.message); }
  }

  return (
    <li className={`group flex gap-3 px-4 lg:px-6 ${compact ? "pt-1" : "pt-4"} ${mine ? "flex-row-reverse" : ""}`}>
      <div className={`w-10 shrink-0 ${mine ? "max-sm:hidden" : ""}`}>{!compact && <Initials id={m.author_id} name={m.author_name} />}</div>
      <div className={`flex min-w-0 max-w-[85%] flex-col lg:max-w-[75%] ${mine ? "items-end" : "items-start"} ${mode === "edit" ? "w-full" : ""}`}>
        <span className={compact ? "sr-only" : "pb-1 text-sm font-bold"}>{m.author_name}{mine && <span className="sr-only"> (bạn)</span>}<span className="sr-only">, </span><time dateTime={at.toISOString()} className="ml-2 font-normal text-muted">{clock(at)}</time></span>
        {mode === "edit" ? <EditForm communityId={communityId} me={me} initial={m.body_md ?? ""} onSave={save} onCancel={close} /> : m.body_html ? (
          <Html className={`prose-content chat-content max-w-full rounded-[14px] px-4 py-2 ${mine ? "rounded-tr-sm bg-mine" : "rounded-tl-sm bg-theirs"}`} html={m.body_html} />
        ) : null}
        {tomb && <p className="rounded-2xl border border-dashed border-border-strong px-4 py-2 text-sm italic text-muted">{tomb}{m.body_html && !mine ? " (nội dung chỉ còn điều hành viên thấy)" : ""}</p>}
        {(m.edited && !tomb || m.status === "pending") && (
          <p className="pt-0.5 text-xs text-muted">{m.status === "pending" ? "Đang chờ duyệt, chỉ bạn và điều hành viên thấy" : "(đã sửa)"}</p>
        )}
        <ReactionBar m={m} readonly={readonly} onReact={(e, on) => void react(e, on)} />
        {tail && compact && <time aria-hidden="true" dateTime={at.toISOString()} className="pt-1 text-xs text-muted">{clock(at)}</time>}
        {mode === "actions" && (
          <div id={actionsId} className={`my-1 flex flex-wrap items-center gap-2 ${mine ? "justify-end" : ""}`} onKeyDown={(e) => { if (e.key === "Escape" && (e.target as HTMLElement).tagName !== "TEXTAREA") close(); }}>
            {!readonly && m.status === "visible" && <ReactionPicker m={m} onReact={(e, on) => { close(); void react(e, on); }} />}
            {mine ? (
              <>
                {!expired && <Button type="button" variant="secondary" onClick={() => setMode("edit")}>Sửa</Button>}
                {m.status === "visible" && <Button type="button" variant="secondary" onClick={() => setMode("delete")}>Xóa</Button>}
              </>
            ) : <ReportButton kind="chat_message" id={m.uid} />}
          </div>
        )}
        {mode === "delete" && (
          <div role="group" aria-label="Xác nhận xóa tin nhắn" className="my-1 flex flex-wrap items-center gap-2" onKeyDown={(e) => { if (e.key === "Escape") close(); }}>
            <span className="text-sm">Xóa tin nhắn này?</span>
            <Button type="button" autoFocus onClick={() => void remove()}>Xóa tin</Button>
            <Button type="button" variant="secondary" onClick={close}>Giữ lại</Button>
          </div>
        )}
        {err && <p role="alert" className="text-sm text-danger">{err}</p>}
      </div>
      {canAct ? (
        <button ref={toggle} type="button" onKeyDown={(e) => { if (e.key === "Escape" && mode !== "view") close(); }} aria-expanded={mode !== "view"} aria-controls={mode === "actions" ? actionsId : undefined}
          onClick={() => { setExpired(tooOld(at)); if (mode === "view") setMode("actions"); else close(); }}
          className="h-8 w-8 shrink-0 self-center rounded-full text-muted hover:bg-soft hover:text-text focus-visible:opacity-100 aria-expanded:opacity-100 group-hover:opacity-100 pointer-fine:opacity-0 pointer-coarse:h-11 pointer-coarse:w-11">
          <span aria-hidden="true">⋯</span><span className="sr-only">Thao tác với tin của {m.author_name} lúc {clock(at)}</span>
        </button>
      ) : null}
    </li>
  );
}

function EditForm({ initial, communityId, me, onSave, onCancel }: { initial: string; communityId: string; me: string; onSave: (b: string) => Promise<void>; onCancel: () => void }) {
  const [body, setBody] = useState(initial);
  const files = useFiles(communityId, body, setBody);
  const [busy, setBusy] = useState(false);
  const ref = useRef<HTMLTextAreaElement>(null);
  useEffect(() => { const t = ref.current; t?.focus(); t?.setSelectionRange(t.value.length, t.value.length); }, []);
  return (
    <form {...files.drop} className="my-1 grid w-full gap-2" onSubmit={(e) => { e.preventDefault(); setBusy(true); void onSave(body).finally(() => setBusy(false)); }}>
      <MentionInput inputRef={ref} communityId={communityId} me={me} aria-label="Sửa tin nhắn" value={files.text} rows={2} onChange={files.setText}
        onKeyDown={(e) => { if (e.key === "Escape") onCancel(); }} className="field-sizing-content max-h-60 w-full rounded-xl border border-border-strong bg-surface p-3" />
      <FileList ctl={files} />
      <div className="flex gap-2">
        <FileButton ctl={files} className="flex h-11 w-11 items-center justify-center rounded-lg text-muted hover:bg-soft hover:text-text" />
        <Button type="submit" disabled={busy || files.busy || !body.trim()}>Lưu</Button>
        <Button type="button" variant="secondary" onClick={onCancel}>Hủy</Button>
      </div>
    </form>
  );
}
