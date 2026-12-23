import { useEffect, useRef, useState } from "react";
import { Link, Navigate, useLocation, useNavigate, useParams } from "react-router-dom";
import { useCommunities, useMe } from "@/components/Shell";
import { Empty, ErrorRetry, ListSkeleton } from "@/components/States";
import { Icon } from "@/components/Icon";
import { Cover, Initials } from "@/components/Initials";
import { FileButton, FileList, useFiles } from "@/components/Files";
import { MentionInput } from "@/components/MentionInput";
import { Button } from "@/components/ui/button";
import { cardCls, fieldCls } from "@/components/ui/kit";
import { call, newKey, type ChannelView, type ChatMessage, type ChatTopic } from "@/lib/api";
import type { SocketStatus } from "@/lib/chatSocket";
import { topicsOf } from "@/lib/chatState";
import { useDraft } from "@/lib/draft";
import { lastChat } from "@/lib/lastChat";
import { relativeTime } from "@/lib/time";
import { ChatInfo } from "./ChatInfo";
import { backCls, Conversation } from "./Conversation";
import { useChat } from "./useChat";

/** Liên kết từ thông báo / hàng đợi duyệt chỉ có id topic ⇒ tra ra kênh rồi chuyển tới đúng trang. */
export function ChatTopicRedirect() {
  const { id = "" } = useParams();
  const [t, setT] = useState<ChatTopic | "gone" | null>(null);
  useEffect(() => {
    const ctl = new AbortController();
    void call<ChatTopic>("GET", `/api/chat-topics/${id}`, undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted) setT(r.ok ? r.data : "gone"); });
    return () => ctl.abort();
  }, [id]);
  if (t === null) return <div className="px-4"><ListSkeleton label="Đang mở cuộc trò chuyện…" /></div>;
  if (t === "gone") return <p role="alert" className="p-6">Không tìm thấy cuộc trò chuyện này, hoặc bạn không còn quyền xem.</p>;
  return <Navigate replace to={`/c/${t.community_id}/chat/${t.channel_id}/${t.id}`} />;
}

export function ChatPage() {
  const { id = "" } = useParams();
  const me = useMe();
  if (me === null) return <div className="px-4"><ListSkeleton label="Đang tải…" /></div>;
  if (me.state !== "authenticated") return <p role="alert" className="p-6">{me.state === "anonymous" ? "Vui lòng đăng nhập để vào phòng trò chuyện." : "Không thể kết nối máy chủ."}</p>;
  return <ChatInner key={id} id={id} me={me.me.id} />;
}

function Unread({ n, muted }: { n: number; muted: boolean }) {
  if (n === 0) return null;
  const label = n > 99 ? "99+" : String(n);
  return <span className={`min-w-6 shrink-0 rounded-full px-2 text-center text-xs font-semibold leading-6 ${muted ? "border border-border-strong text-muted" : "bg-primary text-on-primary"}`}>{label}<span className="sr-only"> tin chưa đọc</span></span>;
}

const item = (on: boolean) => `relative flex min-h-14 items-center gap-3 rounded-xl px-3 py-2.5 ${on ? "bg-tint" : "hover:bg-soft"}`;

function ChatInner({ id, me }: { id: string; me: string }) {
  const { channelId: fromUrl, topicId } = useParams();
  const loc = useLocation();
  const creating = new URLSearchParams(loc.search).has("new") && !topicId;
  const communities = useCommunities();
  const community = communities?.state === "ok" ? communities.items.find((c) => c.id === id) : undefined;
  const [only, setOnly] = useState<string>();
  const channelId = fromUrl ?? only;
  const chat = useChat(id, me, channelId, topicId);
  const nav = useNavigate();
  const [info, setInfo] = useState(() => window.matchMedia?.("(min-width: 80rem)").matches ?? false);
  useEffect(() => lastChat.set(id), [id]);
  const { state } = chat;
  const channels = state.channels;
  // Chỉ có một kênh (đa số cộng đồng): vào thẳng, không bắt bấm thêm.
  const single = channels?.length === 1 ? channels[0].id : undefined;
  if (single !== only) setOnly(single);
  const channel = channels?.find((c) => c.id === channelId);
  const base = `/c/${id}/chat${channelId ? `/${channelId}` : ""}`;
  const right = Boolean(topicId) || creating;
  const readonly = community?.access === "readonly" ? "Bạn chỉ có quyền đọc trong cộng đồng này." : channel?.archived ? "Kênh này đã được lưu trữ, chỉ đọc." : null;
  const staff = community?.role === "moderator" || community?.role === "admin";

  // Chuyển màn ⇒ focus vào tiêu đề của màn mới (lần tải trang đầu tiên giữ nguyên để Tab đầu tiên vẫn là "Bỏ qua…").
  useEffect(() => {
    if (loc.key === "default") return;
    document.getElementById(topicId ? "chat-conv-title" : creating ? "chat-new-title" : fromUrl ? "chat-topics-title" : "chat-channels-title")?.focus();
  }, [loc.key, topicId, creating, fromUrl]);

  if (chat.channelsError === "gone") return <p role="alert" className="p-6">Không tìm thấy cộng đồng này.</p>;
  if (chat.channelsError && channels === null) return <div className="px-4"><ErrorRetry message="Không thể tải phòng trò chuyện." onRetry={() => void chat.loadChannels()} /></div>;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <h1 className="sr-only">Trò chuyện{community ? ` – ${community.name}` : ""}</h1>
      <StatusBar status={chat.status} onRetry={chat.retryNow} />
      <div className="relative flex min-h-0 flex-1 lg:gap-4 lg:px-8 lg:py-4">
        <div className={`${right ? "hidden lg:flex" : "flex"} ${cardCls} min-h-0 w-full flex-col overflow-hidden pt-4 max-lg:rounded-none max-lg:border-0 lg:w-[20rem] lg:shrink-0 2xl:w-[24rem]`}>
          <Rooms id={id} hidden={Boolean(channelId)} onPick={(to) => void nav(`/c/${to}/chat`)} />
          <nav aria-labelledby="chat-channels-title" className={`${channelId ? "hidden lg:block" : ""} max-lg:flex-1 overflow-y-auto px-3 pb-3 lg:max-h-[42%] lg:shrink-0`}>
            <h2 id="chat-channels-title" tabIndex={-1} className="px-3 pb-2 text-lg font-bold">Kênh</h2>
            {channels === null && <ListSkeleton rows={2} label="Đang tải kênh…" />}
            {channels?.length === 0 && <p className="px-3 text-sm text-muted">Chưa có kênh nào.</p>}
            <ul>
              {channels?.map((c) => (
                <li key={c.id}>
                  <Link to={`/c/${id}/chat/${c.id}`} aria-current={c.id === channelId ? "true" : undefined} className={item(c.id === channelId)}>
                    <Initials id={c.id} name={c.name} square />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate font-medium">{c.name}</span>
                      {(c.is_private || c.archived || c.muted) && <span className="block text-xs text-muted">{[c.is_private && "Riêng tư", c.archived && "Lưu trữ", c.muted && "Tắt tiếng"].filter(Boolean).join(" · ")}</span>}
                    </span>
                    <Unread n={c.unread} muted={c.muted} />
                  </Link>
                </li>
              ))}
            </ul>
          </nav>
          {channelId && <Topics key={channelId} chat={chat} channelId={channelId} channel={channel} topicId={topicId} base={base} back={(channels?.length ?? 0) > 1 ? `/c/${id}/chat` : null} canCreate={!readonly} />}
        </div>
        <section aria-label="Hội thoại" className={`${right ? "flex" : "hidden lg:flex"} ${cardCls} min-h-0 min-w-0 flex-1 flex-col overflow-hidden max-lg:rounded-none max-lg:border-0`}>
          {topicId ? <Conversation key={topicId} chat={chat} conv={state.conv?.topicId === topicId ? state.conv : null} topic={state.topics[topicId]} channel={channel} me={me} staff={staff} readonly={readonly} base={base}
              info={community && <button type="button" aria-expanded={info} aria-controls={info ? "chat-info" : undefined} onClick={() => setInfo((v) => !v)} className={`flex h-11 w-11 items-center justify-center rounded-xl border border-border hover:bg-soft ${info ? "bg-tint text-primary" : ""}`}><Icon name="info" /><span className="sr-only">Thông tin cuộc trò chuyện</span></button>} />
            : creating && channelId && !readonly ? <NewTopic me={me} communityId={id} key={channelId} channelId={channelId} channel={channel} base={base} />
            : <div className="m-auto p-6 text-center text-muted">{channelId ? "Chọn một chủ đề để xem cuộc trò chuyện." : "Chọn một kênh để xem các chủ đề."}</div>}
        </section>
        {topicId && info && community && <ChatInfo community={community} items={state.conv?.topicId === topicId && state.conv.status === "ok" ? state.conv.items : []} onClose={() => setInfo(false)} />}
      </div>
    </div>
  );
}

/** Đổi phòng giữa các cộng đồng mà không phải quay ra ngoài. */
function Rooms({ id, hidden, onPick }: { id: string; hidden: boolean; onPick: (id: string) => void }) {
  const res = useCommunities();
  const items = res?.state === "ok" ? res.items : [];
  const cur = items.find((c) => c.id === id);
  if (!cur) return null;
  return (
    <div className={`${hidden ? "max-lg:hidden" : ""} flex items-center gap-3 px-5 pb-4`}>
      <Cover community={cur} className="h-11 w-11 shrink-0 rounded-lg" />
      {items.length === 1 ? <p className="min-w-0 truncate font-bold">{cur.name}</p> : (
        <div className="min-w-0 flex-1"><label htmlFor="chat-room" className="sr-only">Phòng trò chuyện của</label>
          <select id="chat-room" value={id} onChange={(e) => onPick(e.target.value)} className={`${fieldCls} min-h-11 w-full truncate px-3 text-sm font-semibold`}>{items.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}</select></div>
      )}
    </div>
  );
}

function Topics({ chat, channelId, channel, topicId, base, back, canCreate }: { chat: ReturnType<typeof useChat>; channelId: string; channel: ChannelView | undefined; topicId: string | undefined; base: string; back: string | null; canCreate: boolean }) {
  const list = chat.state.lists[channelId];
  const topics = topicsOf(chat.state, channelId);
  const [busy, setBusy] = useState(false);
  const mute = () => channel && void call<{ muted: boolean }>("PUT", `/api/channels/${channelId}/mute`, { muted: !channel.muted }).then((r) => { if (r.ok) chat.dispatch({ t: "muteChannel", id: channelId, muted: r.data.muted }); });
  const more = async (before: number) => { setBusy(true); await chat.loadTopics(channelId, before); setBusy(false); };
  return (
    <nav aria-labelledby="chat-topics-title" className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 border-border px-6 pt-4 lg:border-t">
        {back && <Link to={back} className={backCls}><Icon name="back" /><span className="sr-only">Về danh sách kênh</span></Link>}
        <h2 id="chat-topics-title" tabIndex={-1} className="min-w-0 flex-1 text-lg font-bold">Chủ đề{channel && <span className="block truncate font-sans text-sm font-normal text-muted">{channel.name}</span>}</h2>
        {channel && <button type="button" onClick={mute} className="min-h-11 text-sm text-primary underline">{channel.muted ? "Bật tiếng" : "Tắt tiếng"}<span className="sr-only"> kênh {channel.name}</span></button>}
      </div>
      {canCreate && <div className="px-6 py-2"><Button asChild className="w-full"><Link to={`${base}?new=1`}><Icon name="plus" />Chủ đề mới</Link></Button></div>}
      <div className={`min-h-0 flex-1 px-3 pt-1 pb-3 ${list === undefined ? "overflow-hidden" : "overflow-y-auto"}`}>
        {list === undefined && <ListSkeleton rows={4} label="Đang tải chủ đề…" />}
        {list === "error" && <ErrorRetry message="Không thể tải chủ đề." onRetry={() => void chat.loadTopics(channelId)} />}
        {list && list !== "error" && topics.length === 0 && <Empty>Chưa có chủ đề nào trong kênh này.</Empty>}
        {list && list !== "error" && (
          <ul>
            {topics.map((t) => (
              <li key={t.id}>
                <Link to={`/c/${t.community_id}/chat/${t.channel_id}/${t.id}`} aria-current={t.id === topicId ? "page" : undefined} className={item(t.id === topicId)}>
                  <Initials id={t.id} name={t.title} person={false} />
                  <span className="min-w-0 flex-1">
                    <span className={`block truncate ${t.unread > 0 && !t.muted ? "font-semibold" : "font-medium"}`}>{t.title}</span>
                    <span className="block truncate text-sm text-muted">{t.last_excerpt ? `${t.last_author}: ${t.last_excerpt}` : "Tin cuối không còn hiển thị"}</span>
                    <span className="block text-xs text-muted">{t.resolved ? "✔ Đã xong · " : ""}{t.muted ? "Tắt tiếng · " : ""}{relativeTime(t.last_message_at)}</span>
                  </span>
                  <Unread n={t.unread} muted={t.muted} />
                </Link>
              </li>
            ))}
          </ul>
        )}
        {list && list !== "error" && list.next !== null && <Button type="button" variant="secondary" className="mt-2 w-full" disabled={busy} onClick={() => void more(list.next ?? 0)}>{busy ? "Đang tải…" : "Xem thêm"}</Button>}
      </div>
    </nav>
  );
}

/** Dải trạng thái kết nối. Chờ 1,5 s mới hiện để không nhấp nháy khi mạng chập chờn. */
function StatusBar({ status, onRetry }: { status: SocketStatus; onRetry: () => void }) {
  const [late, setLate] = useState(false);
  const bad = status !== "online";
  useEffect(() => {
    if (!bad) return;
    const t = setTimeout(() => setLate(true), 1_500);
    return () => { clearTimeout(t); setLate(false); };
  }, [bad]);
  const show = status === "replaced" || status === "signed_out" || (bad && late);
  return (
    <div role="status">
      {show && (
        <div className="flex flex-wrap items-center gap-3 bg-warning-bg px-4 py-2 text-sm text-warning-text">
          {status === "replaced" ? <><span>Bạn đang mở trò chuyện ở quá nhiều tab, tab này đã tạm dừng cập nhật.</span><Button type="button" variant="secondary" onClick={onRetry}>Dùng tab này</Button></>
            : status === "signed_out" ? <><span>Phiên đăng nhập đã hết hạn.</span><a className="font-semibold underline" href="/auth/login">Đăng nhập lại</a></>
            : status === "connecting" ? "Đang kết nối…" : "Đang kết nối lại… Tin mới sẽ hiện khi có kết nối."}
        </div>
      )}
    </div>
  );
}

function NewTopic({ me, communityId, channelId, channel, base }: { me: string; communityId: string; channelId: string; channel: ChannelView | undefined; base: string }) {
  const nav = useNavigate();
  const title = useDraft(`draft:chat-topic:${channelId}:title`);
  const body = useDraft(`draft:chat-topic:${channelId}:body`);
  const files = useFiles(communityId, body.value, body.set);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const key = useRef(newKey());
  const box = useRef<HTMLTextAreaElement>(null);
  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setErr(null);
    const r = await call<ChatMessage>("POST", `/api/channels/${channelId}/chat-topics`, { title: title.value.trim(), body_md: body.value }, { idempotencyKey: key.current });
    setBusy(false);
    if (r.ok) { title.clear(); body.clear(); void nav(`${base}/${r.data.topic_id}`, { replace: true }); }
    else {
      setErr(r.message);
      // 422 = nội dung chưa hợp lệ, người dùng sẽ sửa ⇒ khóa mới. Lỗi mạng thì giữ khóa để không tạo trùng.
      if (r.status === 422) key.current = newKey();
    }
  }
  return (
    <form {...files.drop} onSubmit={(e) => void submit(e)} className="w-full max-w-[720px] overflow-y-auto p-4 lg:p-8" aria-labelledby="chat-new-title">
      <Link to={base} className={backCls}><Icon name="back" /><span className="sr-only">Về danh sách chủ đề</span></Link>
      <h2 id="chat-new-title" tabIndex={-1} className="text-2xl font-bold">Chủ đề mới{channel ? ` trong kênh ${channel.name}` : ""}</h2>
      <label htmlFor="ct-title" className="mt-4 block font-medium">Tên chủ đề <span className="font-normal text-muted">(tối đa 120 ký tự)</span></label>
      <input id="ct-title" required maxLength={120} value={title.value} onChange={(e) => title.set(e.target.value)} className="mt-1 min-h-11 w-full rounded-xl border border-border-strong bg-surface p-3" />
      <label htmlFor="ct-body" className="mt-4 block font-medium">Tin nhắn đầu tiên</label>
      <MentionInput id="ct-body" inputRef={box} me={me} communityId={communityId} required={files.files.length === 0} rows={5} value={files.text} onChange={files.setText} className="mt-1 w-full rounded-xl border border-border-strong bg-surface p-3" />
      <FileList ctl={files} />
      <FileButton ctl={files} className="mt-1 flex h-11 w-11 items-center justify-center rounded-lg text-muted hover:bg-soft hover:text-text" />
      {err && <p role="alert" className="mt-3 text-danger">{err}</p>}
      <div className="mt-4 flex gap-3">
        <Button type="submit" disabled={busy || files.busy}>{busy ? "Đang tạo…" : "Tạo chủ đề"}</Button>
        <Button asChild variant="secondary"><Link to={base}>Hủy</Link></Button>
      </div>
    </form>
  );
}
