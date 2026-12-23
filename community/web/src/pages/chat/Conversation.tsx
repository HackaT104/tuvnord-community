import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Link } from "react-router-dom";
import { ErrorRetry, ListSkeleton } from "@/components/States";
import { Icon } from "@/components/Icon";
import { Button } from "@/components/ui/button";
import { call, type ChannelView, type ChatMessage, type ChatTopic } from "@/lib/api";
import { plain, rows, type Conversation as Conv, type Pending } from "@/lib/chatState";
import { useDraft } from "@/lib/draft";
import { splitFiles } from "@/lib/files";
import { decode, MAX_MENTIONS } from "@/lib/mention";
import { FileButton, FileList, useFiles } from "@/components/Files";
import { MentionInput } from "@/components/MentionInput";
import { MessageRow } from "./Message";
import type { Chat } from "./useChat";

const MAX = 8000;
const NONE: ChatMessage[] = [];

export function Conversation({ chat, conv, topic, channel, me, staff, readonly, base, info }: {
  chat: Chat; conv: Conv | null; topic: ChatTopic | undefined; channel: ChannelView | undefined; me: string; staff: boolean; readonly: string | null; base: string; info: React.ReactNode;
}) {
  const { markRead, setSeen, loadOlder, dispatch } = chat;
  const topicId = conv?.topicId ?? "";
  const items = conv?.status === "ok" ? conv.items : NONE;
  const outbox = useMemo(() => chat.state.outbox.filter((o) => o.topicId === topicId), [chat.state.outbox, topicId]);
  const list = useMemo(() => rows(items, conv?.divider ?? null, me), [items, conv?.divider, me]);
  const box = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLLIElement>(null);
  const stick = useRef(true);
  const opened = useRef(false);
  const keep = useRef<number | null>(null); // chiều cao trước khi chèn tin cũ
  const [away, setAway] = useState(false);
  const [busy, setBusy] = useState(false);
  const lastId = items.at(-1)?.id ?? 0;
  const communityId = channel?.community_id ?? topic?.community_id ?? "";

  const settle = useCallback(() => {
    const el = box.current;
    if (!el || !opened.current) return;
    const bottom = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
    stick.current = bottom;
    setAway(!bottom);
    const looking = bottom && document.visibilityState === "visible";
    setSeen(looking);
    if (looking && topic && lastId > 0) markRead(topic, lastId);
  }, [lastId, topic, markRead, setSeen]);

  // Lần đầu: tới vạch chưa đọc (nếu có), không thì xuống cuối. Sau đó chỉ bám đáy khi người dùng đang ở đáy.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || conv?.status !== "ok") return;
    if (!opened.current) {
      opened.current = true;
      if (mark.current) el.scrollTop = mark.current.offsetTop - 16; else el.scrollTop = el.scrollHeight;
    } else if (keep.current !== null) {
      el.scrollTop += el.scrollHeight - keep.current;
      keep.current = null;
    } else if (stick.current) el.scrollTop = el.scrollHeight;
    settle();
  }, [items, outbox, conv?.status, settle]);

  // Ảnh tải muộn, ô soạn cao lên, bàn phím ảo bật: nội dung đổi kích thước mà không có tin mới.
  useEffect(() => {
    if (!inner.current || !box.current || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => { const el = box.current; if (el && stick.current && opened.current) el.scrollTop = el.scrollHeight; });
    ro.observe(inner.current);
    ro.observe(box.current);
    return () => ro.disconnect();
  }, [conv?.status]);
  useEffect(() => {
    document.addEventListener("visibilitychange", settle);
    return () => document.removeEventListener("visibilitychange", settle);
  }, [settle]);
  useEffect(() => () => setSeen(false), [setSeen]);

  const older = async () => {
    setBusy(true);
    keep.current = box.current?.scrollHeight ?? null;
    if (!(await loadOlder())) keep.current = null;
    setBusy(false);
  };
  const toBottom = () => { const el = box.current; if (el) { el.scrollTop = el.scrollHeight; settle(); el.focus(); } };

  if (conv?.status === "gone") return <p role="alert" className="p-6">Không tìm thấy cuộc trò chuyện này, hoặc bạn không còn quyền xem.</p>;
  return (
    <>
      <header className="flex flex-wrap items-center gap-x-3 gap-y-2 border-b border-border bg-surface px-4 py-3 lg:px-6">
        <Link to={base} className={backCls}><Icon name="back" /><span className="sr-only">Về danh sách chủ đề</span></Link>
        <div className="min-w-0 flex-1 basis-40">
          <h2 id="chat-conv-title" tabIndex={-1} className="break-words text-xl font-bold leading-snug">{topic?.title ?? "Đang tải…"}</h2>
          <p className="text-sm text-muted">{channel?.name}{topic?.resolved ? " · ✔ Đã xong" : ""}{topic?.muted ? " · Đang tắt tiếng" : ""}</p>
        </div>
        {topic && <TopicActions topic={topic} canResolve={!readonly && (topic.created_by === me || staff)} onChange={(t) => dispatch({ t: "topic", topic: t })} />}
        {info}
      </header>
      <div className="relative min-h-0 flex-1">
        <div ref={box} onScroll={settle} role="region" aria-label="Tin nhắn" tabIndex={0} className="relative h-full overflow-y-auto overscroll-contain pb-4 focus-visible:-outline-offset-2">
          <div ref={inner}>
            {(conv === null || conv.status === "loading") && <div className="px-4"><ListSkeleton rows={4} label="Đang tải tin nhắn…" /></div>}
            {conv?.status === "error" && <div className="px-4"><ErrorRetry message="Không thể tải tin nhắn." onRetry={() => void chat.loadConv(topicId)} /></div>}
            {conv?.status === "ok" && conv.hasOlder && (
              <div className="pb-2 text-center"><Button type="button" variant="secondary" disabled={busy} onClick={() => void older()}>{busy ? "Đang tải…" : "Tải tin cũ hơn"}</Button></div>
            )}
            <ol aria-label="Các tin nhắn">
              {list.map(({ m, day, unreadStart, compact, tail }) => (
                <Fragment key={m.uid}>
                  {day && <li className="flex items-center gap-3 px-4 pt-5 pb-1 text-xs font-semibold text-muted lg:px-6"><Rule /><span className="rounded-lg bg-soft px-3 py-1">{day}</span><Rule /></li>}
                  {unreadStart && <li ref={mark} className="flex items-center gap-3 px-4 pt-4 text-xs font-bold text-danger lg:px-6"><Rule />Tin chưa đọc<Rule /></li>}
                  <MessageRow m={m} compact={compact} tail={tail} mine={m.author_id === me} me={me} communityId={communityId} readonly={readonly !== null} onChanged={(x) => dispatch({ t: "message", message: x })}
                    onReact={(emoji, on) => dispatch({ t: "react", uid: m.uid, emoji, on })} />
                </Fragment>
              ))}
              {outbox.map((o) => <PendingRow key={o.key} o={o} offline={chat.status !== "online"} onRetry={() => dispatch({ t: "sendFailed", key: o.key, error: null })} onDiscard={() => dispatch({ t: "discard", key: o.key })} />)}
            </ol>
          </div>
        </div>
        {away && conv?.status === "ok" && (
          <Button type="button" className="absolute bottom-3 left-1/2 -translate-x-1/2 rounded-full shadow-lg" onClick={toBottom}>
            {topic && topic.unread > 0 ? `↓ ${topic.unread > 99 ? "99+" : topic.unread} tin mới` : "↓ Xuống cuối"}
          </Button>
        )}
      </div>
      <Announcer arrived={chat.arrived} topicId={topicId} />
      {readonly ? <p className="border-t border-border px-4 lg:px-6 py-3 text-sm text-muted">{readonly}</p>
        : <Composer topicId={topicId} communityId={communityId} me={me} disabled={chat.status === "signed_out"} onSend={(b) => { stick.current = true; chat.send(topicId, b); }} />}
    </>
  );
}

export const backCls = "-ml-2 flex h-11 w-11 shrink-0 items-center justify-center rounded-full text-primary hover:bg-soft lg:hidden";
const Rule = () => <span aria-hidden="true" className="h-px flex-1 bg-current opacity-25" />;

function PendingRow({ o, offline, onRetry, onDiscard }: { o: Pending; offline: boolean; onRetry: () => void; onDiscard: () => void }) {
  const waiting = splitFiles(o.body);
  return (
    <li className="flex flex-col items-end px-4 pt-2 lg:px-6">
      <p className="max-w-[85%] whitespace-pre-wrap break-words rounded-[14px] rounded-tr-sm border border-dashed border-primary bg-soft px-4 py-2 lg:max-w-[75%]">{decode(waiting.text).text}{waiting.files.length > 0 && <span className="block text-sm text-muted">{waiting.files.length} tệp đính kèm</span>}</p>
      {o.error === null ? <p className="pt-1 text-xs text-muted">{offline ? "Chờ kết nối để gửi…" : "Đang gửi…"}</p> : (
        <div role="alert" className="flex flex-wrap items-center gap-2 text-sm text-danger">
          <span>Chưa gửi: {o.error}</span>
          <Button type="button" variant="secondary" onClick={onRetry}>Gửi lại</Button>
          <Button type="button" variant="secondary" onClick={onDiscard}>Bỏ tin này</Button>
        </div>
      )}
    </li>
  );
}

function TopicActions({ topic, canResolve, onChange }: { topic: ChatTopic; canResolve: boolean; onChange: (t: ChatTopic) => void }) {
  const [err, setErr] = useState(false);
  const mute = () => void call<{ muted: boolean }>("PUT", `/api/chat-topics/${topic.id}/mute`, { muted: !topic.muted }).then((r) => { setErr(!r.ok); if (r.ok) onChange({ ...topic, muted: r.data.muted }); });
  const resolve = () => void call<ChatTopic>("PATCH", `/api/chat-topics/${topic.id}`, { resolved: !topic.resolved }).then((r) => { setErr(!r.ok); if (r.ok) onChange(r.data); });
  return (
    <div className="flex flex-wrap items-center gap-2">
      {canResolve && <Button type="button" variant="secondary" className="px-3" onClick={resolve}>{topic.resolved ? "Mở lại" : "Đánh dấu xong"}</Button>}
      <Button type="button" variant="secondary" className="px-3" onClick={mute}>{topic.muted ? "Bật tiếng" : "Tắt tiếng"}</Button>
      {err && <span role="alert" className="text-sm text-danger">Không lưu được.</span>}
    </div>
  );
}

/** Thông báo cho trình đọc màn hình: gộp mọi tin đến trong 4 giây thành MỘT câu, thay vì đọc từng tin. */
function Announcer({ arrived, topicId }: { arrived: ChatMessage[]; topicId: string }) {
  const [text, setText] = useState("");
  const from = useRef(arrived.length ? arrived[arrived.length - 1].id : 0);
  const latest = useRef(arrived);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => {
    latest.current = arrived;
    if (timer.current !== undefined || !arrived.some((m) => m.topic_id === topicId && m.id > from.current)) return;
    timer.current = setTimeout(() => {
      timer.current = undefined;
      const fresh = latest.current.filter((m) => m.topic_id === topicId && m.id > from.current);
      from.current = latest.current.at(-1)?.id ?? from.current;
      const one = fresh[0];
      if (!one) return;
      setText(fresh.length > 1 ? `${fresh.length > 20 ? "Hơn 20" : fresh.length} tin nhắn mới` : `${one.author_name}: ${plain(one.body_html).slice(0, 160)}`);
    }, 4_000);
  }, [arrived, topicId]);
  useEffect(() => () => { clearTimeout(timer.current); timer.current = undefined; }, []);
  return <p role="status" className="sr-only">{text}</p>;
}

function Composer({ topicId, communityId, me, disabled, onSend }: { topicId: string; communityId: string; me: string; disabled: boolean; onSend: (b: string) => void }) {
  const d = useDraft(`draft:chat:${topicId}`);
  const ref = useRef<HTMLTextAreaElement>(null);
  const files = useFiles(communityId, d.value, d.set);
  const over = [...d.value].length - MAX;
  const people = new Set(decode(d.value).picks.map((p) => p.id)).size;
  const submit = () => {
    if (disabled || files.busy || over > 0 || !d.value.trim()) return;
    onSend(d.value.trim());
    d.clear();
    ref.current?.focus();
  };
  return (
    <form className="border-t border-border px-3 pt-3 pb-3 lg:px-5" {...files.drop} onSubmit={(e) => { e.preventDefault(); submit(); }}>
      <FileList ctl={files} />
      <div className="flex items-end gap-2">
        <FileButton ctl={files} className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-border text-muted hover:bg-soft hover:text-text" />
        <label htmlFor="chat-input" className="sr-only">Soạn tin nhắn</label>
        <MentionInput id="chat-input" inputRef={ref} communityId={communityId} me={me} rows={1} value={files.text} placeholder="Soạn tin nhắn…" aria-describedby="chat-hint" onChange={files.setText}
          onKeyDown={(e) => {
            // isComposing/229: bộ gõ tiếng Việt đang ghép dấu, Enter lúc này thuộc về bộ gõ. Bàn phím cảm ứng: Enter là xuống dòng.
            if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing || e.keyCode === 229 || window.matchMedia?.("(pointer: coarse)").matches) return;
            e.preventDefault();
            submit();
          }}
          className="field-sizing-content max-h-40 block min-h-11 w-full resize-none rounded-xl border border-border-strong bg-surface px-4 py-2.5" />
        <Button type="submit" disabled={disabled || files.busy || over > 0 || !d.value.trim()} className="h-11 w-12 shrink-0 px-0"><Icon name="send" /><span className="sr-only">Gửi</span></Button>
      </div>
      <p id="chat-hint" className={`mt-1 text-xs ${over > 0 ? "text-danger" : "text-muted"}`}>
        {over > 0 ? `Dài quá ${over} ký tự (tối đa ${MAX}).` : <><span className="pointer-coarse:hidden">Enter để gửi, Shift+Enter để xuống dòng. </span>Gõ @ để nhắc tên. Hỗ trợ Markdown.{people > MAX_MENTIONS && ` Chỉ ${MAX_MENTIONS} người đầu tiên được báo.`}</>}
      </p>
    </form>
  );
}

