import { useEffect, useState } from "react";
import { Link, NavLink, useParams } from "react-router-dom";
import { Button } from "@/components/ui/button";
import { Page } from "@/components/ui/kit";
import { call, type ModlogPageData, type ReviewItemView, type ReviewQueueData } from "@/lib/api";
import { fileUrl } from "@/lib/files";
import { scanText } from "@/lib/scan";

const KIND: Record<string, string> = { question: "Câu hỏi", answer: "Câu trả lời", comment: "Bình luận", topic: "Chủ đề", post: "Bài diễn đàn", chat_message: "Tin nhắn chat" };
const LOG: Record<string, string> = {
  hide: "Ẩn", remove: "Gỡ", restore: "Khôi phục", approve: "Duyệt", reject: "Từ chối", dismiss: "Bỏ qua báo cáo", silence: "Hạn chế đăng bài",
  suspend: "Đình chỉ", unsanction: "Thu hồi hạn chế", close: "Đóng", reopen: "Mở lại", pin: "Ghim", unpin: "Bỏ ghim", setting_change: "Đổi cài đặt",
};

/** Liên kết "Kiểm duyệt": chỉ hiện nếu API cho phép (staff) — không đoán quyền ở client. */
export function ModLink({ communityId, className, children }: { communityId: string; className: (s: { isActive: boolean }) => string; children: React.ReactNode }) {
  const [ok, setOk] = useState(false);
  useEffect(() => {
    const ctl = new AbortController();
    void call("GET", `/api/communities/${communityId}/moderation-settings`, undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted) setOk(r.ok); });
    return () => ctl.abort();
  }, [communityId]);
  return ok ? <NavLink className={className} to={`/c/${communityId}/moderation`}>{children}</NavLink> : null;
}

export function ModerationPage() {
  const { id = "" } = useParams();
  return <Moderation key={id} id={id} />;
}

function ItemCard({ it, onResolve }: { it: ReviewItemView; onResolve: (id: number, action: string, reason: string) => void }) {
  const [reason, setReason] = useState("");
  const isFlag = it.kind === "flag";
  return (
    <li className="min-w-0 break-words rounded-2xl border border-border bg-surface shadow-card p-5">
      <p className="text-sm text-muted">
        {isFlag ? `Bị báo cáo ${it.flag_count} lần` : "Chờ duyệt trước"} · {KIND[it.target_kind] ?? it.target_kind}
        {it.author_name ? ` · ${it.author_name}` : ""}{it.current_status ? ` · trạng thái: ${it.current_status}` : ""}
      </p>
      {isFlag && it.reasons.length > 0 && (
        <ul className="mt-1 list-disc pl-5 text-sm">{it.reasons.map((r, i) => <li key={i}>{r}</li>)}</ul>
      )}
      {isFlag && it.snapshot && (<><p className="mt-2 text-xs font-semibold text-muted">Nội dung lúc báo cáo</p><p className="whitespace-pre-wrap text-sm">{it.snapshot}</p></>)}
      {it.current_excerpt && it.current_excerpt !== it.snapshot && (<><p className="mt-2 text-xs font-semibold text-muted">Nội dung hiện tại</p><p className="whitespace-pre-wrap text-sm">{it.current_excerpt}</p></>)}
      {it.attachments.length > 0 && (
        <ul aria-label="Tệp của nội dung này" className="mt-2 flex flex-wrap gap-2 text-sm">
          {it.attachments.map((f) => (
            <li key={f.id}><a href={fileUrl(f.id)} target="_blank" rel="noopener" className="text-primary underline">
              {f.kind === "image" ? <img src={fileUrl(f.id)} alt={`Ảnh đính kèm ${f.name}`} loading="lazy" className="h-28 w-28 rounded-xl border border-border bg-soft object-contain" /> : `${f.name} (PDF)`}
            </a>{f.scan !== "clean" && <span className="text-muted"> {scanText(f.scan)}</span>}</li>
          ))}
        </ul>
      )}
      {it.object_id && <p className="mt-1 text-sm"><Link className="text-primary underline" to={it.object_kind === "chat_topic" ? `/chat-topics/${it.object_id}` : it.object_kind === "topic" ? `/t/${it.object_id}` : `/q/${it.object_id}`}>Mở nội dung</Link></p>}
      {it.status === "pending" && (
        <div className="mt-3 grid gap-2">
          <label htmlFor={`why-${it.id}`} className="text-sm">Lý do (bắt buộc khi gỡ/từ chối)</label>
          <input id={`why-${it.id}`} value={reason} onChange={(e) => setReason(e.target.value)} className="rounded-xl border border-border-strong bg-surface p-2" />
          <div className="flex gap-2">
            {isFlag ? (
              <>
                <Button type="button" variant="secondary" onClick={() => onResolve(it.id, "dismiss", reason)}>Bỏ qua báo cáo</Button>
                <Button type="button" onClick={() => onResolve(it.id, "remove", reason)}>Gỡ nội dung</Button>
              </>
            ) : (
              <>
                <Button type="button" onClick={() => onResolve(it.id, "approve", reason)}>Duyệt</Button>
                <Button type="button" variant="secondary" onClick={() => onResolve(it.id, "reject", reason)}>Từ chối</Button>
              </>
            )}
          </div>
        </div>
      )}
    </li>
  );
}

function Moderation({ id }: { id: string }) {
  const [tab, setTab] = useState<"queue" | "log">("queue");
  const [queue, setQueue] = useState<ReviewQueueData | "forbidden" | "error" | null>(null);
  const [log, setLog] = useState<ModlogPageData | null>(null);
  const [version, setVersion] = useState(0);
  const [err, setErr] = useState("");
  useEffect(() => {
    const ctl = new AbortController();
    void call<ReviewQueueData>("GET", `/api/communities/${id}/review-queue`, undefined, { signal: ctl.signal }).then((r) => {
      if (ctl.signal.aborted) return;
      setQueue(r.ok ? r.data : r.status === 403 || r.status === 404 ? "forbidden" : "error");
    });
    return () => ctl.abort();
  }, [id, version]);
  useEffect(() => {
    if (tab !== "log") return;
    const ctl = new AbortController();
    void call<ModlogPageData>("GET", `/api/communities/${id}/modlog`, undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setLog(r.data); });
    return () => ctl.abort();
  }, [id, tab, version]);

  const resolve = (item: number, action: string, reason: string) => {
    setErr("");
    void call("POST", `/api/review-items/${item}/resolve`, { action, reason: reason || undefined }).then((r) => {
      if (r.ok) setVersion((v) => v + 1);
      else setErr(r.status === 409 ? "Mục này đã được xử lý bởi người khác." : r.status === 422 ? "Cần nêu lý do (≥ 3 ký tự)." : "Không xử lý được.");
    });
  };

  if (queue === "forbidden") return <section className="px-4 py-8 lg:px-10"><h1 className="font-serif text-2xl font-semibold">Kiểm duyệt</h1><p role="alert" className="mt-4 text-danger">Bạn không có quyền kiểm duyệt cộng đồng này.</p></section>;
  return (
    <Page labelledby="mod-title">
      <p><Link className="text-primary underline" to={`/c/${id}`}>← Cộng đồng</Link></p>
      <h1 id="mod-title" className="mt-3 font-serif text-2xl font-semibold">Kiểm duyệt</h1>
      <div role="group" aria-label="Chế độ xem" className="mt-4 flex gap-2">
        <Button type="button" variant={tab === "queue" ? "primary" : "secondary"} aria-pressed={tab === "queue"} onClick={() => setTab("queue")}>Hàng đợi</Button>
        <Button type="button" variant={tab === "log" ? "primary" : "secondary"} aria-pressed={tab === "log"} onClick={() => setTab("log")}>Nhật ký</Button>
      </div>
      {err && <p role="alert" className="mt-3 text-danger">{err}</p>}
      {tab === "queue" && (
        <>
          {queue === null && <p role="status" className="mt-6 text-muted">Đang tải…</p>}
          {queue === "error" && <p role="alert" className="mt-6 text-danger">Không thể tải hàng đợi.</p>}
          {queue !== null && queue !== "error" && (
            queue.items.length === 0 ? <p className="mt-6 text-muted">Hàng đợi trống.</p> : (
              <ul className="mt-4 grid gap-3">{queue.items.map((it) => <ItemCard key={it.id} it={it} onResolve={resolve} />)}</ul>
            )
          )}
        </>
      )}
      {tab === "log" && (
        log === null ? <p role="status" className="mt-6 text-muted">Đang tải…</p> : log.items.length === 0 ? <p className="mt-6 text-muted">Chưa có hành động nào.</p> : (
          <table className="mt-4 w-full text-left text-sm">
            <caption className="sr-only">Nhật ký kiểm duyệt</caption>
            <thead><tr><th scope="col" className="p-2">Thời điểm</th><th scope="col" className="p-2">Người thực hiện</th><th scope="col" className="p-2">Hành động</th><th scope="col" className="p-2">Lý do</th></tr></thead>
            <tbody>
              {log.items.map((m) => (
                <tr key={m.id} className="border-t border-border">
                  <td className="p-2">{m.created_at.slice(0, 16).replace("T", " ")}</td>
                  <td className="p-2">{m.actor_name ?? "Hệ thống"}</td>
                  <td className="p-2">{LOG[m.kind] ?? m.kind}{m.is_revert ? " (hoàn tác)" : ""}</td>
                  <td className="p-2">{m.reason}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )
      )}
    </Page>
  );
}
