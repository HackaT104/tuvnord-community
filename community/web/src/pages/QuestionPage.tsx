import { useEffect, useRef, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { Editor } from "@/components/Editor";
import { Initials } from "@/components/Initials";
import { barCls, CopyLink, Reaction } from "@/components/PostActions";
import { useMe, useOpened } from "@/components/Shell";
import { Byline, cardCls, h1Cls, h2Cls, Tags } from "@/components/ui/kit";
import { Button } from "@/components/ui/button";
import { call, newKey, type AnswerView, type CommentView, type MyVotes, type Me, type QuestionView } from "@/lib/api";
import { ErrorRetry, ListSkeleton } from "@/components/States";
import { useDraft } from "@/lib/draft";
import { relativeTime } from "@/lib/time";
import { WatchControl } from "./WatchControl";
import { ReportButton } from "./ReportButton";

/** HTML đã được server sanitize (allow-list) trước khi lưu; đây là nơi duy nhất dùng dangerouslySetInnerHTML. */
function Html({ html }: { html: string }) {
  return <div className="prose-content mt-3" dangerouslySetInnerHTML={{ __html: html }} />;
}

function Comments({ base }: { base: string }) {
  const me = useMe();
  const [items, setItems] = useState<CommentView[] | null>(null);
  const [text, setText] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const key = useRef(newKey());
  useEffect(() => {
    const ctl = new AbortController();
    void call<CommentView[]>("GET", base, undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted && r.ok) setItems(r.data); });
    return () => ctl.abort();
  }, [base]);
  async function add(e: React.FormEvent) {
    e.preventDefault();
    setErr(null);
    const r = await call<CommentView>("POST", base, { body: text }, { idempotencyKey: key.current });
    if (r.ok) { setItems((p) => [...(p ?? []), r.data]); setText(""); key.current = newKey(); }
    else setErr(r.status === 403 ? "Bạn không thể bình luận ở đây." : r.message);
  }
  return (
    <div className="mt-2 border-t border-border py-3">
      <ul className="grid gap-3 text-sm">
        {(items ?? []).map((c) => (
          <li key={c.id} className="flex gap-3">
            <Initials id={c.author_id} name={c.author_name} className="!h-8 !w-8 !text-xs" />
            <p className="min-w-0 flex-1 break-words pt-1"><span className="font-semibold">{c.author_name}:</span> <span>{/* văn bản thuần: React escape */}{c.body}</span></p>
          </li>
        ))}
      </ul>
      <form onSubmit={(e) => void add(e)} className={`flex items-center gap-2 ${items?.length ? "mt-3" : ""}`}>
        {me?.state === "authenticated" && <Initials id={me.me.id} name={me.me.display_name} className="!h-8 !w-8 !text-xs max-sm:hidden" />}
        <label className="sr-only" htmlFor={`c-${base}`}>Thêm bình luận</label>
        <input id={`c-${base}`} required minLength={2} maxLength={600} value={text} onChange={(e) => setText(e.target.value)}
          className="min-h-11 min-w-0 flex-1 rounded-full border border-border-strong bg-soft px-4 text-sm" placeholder="Thêm bình luận" />
        <Button type="submit" variant="secondary" className="px-4">Gửi</Button>
      </form>
      {err && <p role="alert" className="mt-1 text-sm text-danger">{err}</p>}
    </div>
  );
}

export function QuestionPage() {
  const { id = "" } = useParams();
  // key=id: đổi id ⇒ mount lại, trạng thái "loading" được đặt lại mà không cần setState trong effect.
  return <QuestionInner key={id} id={id} />;
}

function QuestionInner({ id }: { id: string }) {
  const [q, setQ] = useState<QuestionView | null>(null);
  const [answers, setAnswers] = useState<AnswerView[]>([]);
  const [state, setState] = useState<"loading" | "ok" | "notfound" | "error">("loading");
  const draft = useDraft(`draft:a:${id}`);
  const body = draft.value, setBody = draft.set;
  const [err, setErr] = useState<string | null>(null);
  const [mv, setMv] = useState<MyVotes | null>(null);
  const [meId, setMeId] = useState<string | null>(null);
  const [acceptErr, setAcceptErr] = useState<string | null>(null);
  const [sent, setSent] = useState(false);
  const [version, setVersion] = useState(0);
  const key = useRef(newKey());
  const { report } = useOpened();

  useEffect(() => {
    const ctl = new AbortController();
    const opts = { signal: ctl.signal };
    void Promise.all([
      call<QuestionView>("GET", `/api/questions/${id}`, undefined, opts),
      call<AnswerView[]>("GET", `/api/questions/${id}/answers`, undefined, opts),
      call<MyVotes>("GET", `/api/questions/${id}/my-votes`, undefined, opts),
      call<Me>("GET", "/api/me", undefined, opts),
    ]).then(([a, b, v, m]) => {
      if (ctl.signal.aborted) return;
      if (!a.ok) { setState(a.status === 404 ? "notfound" : "error"); return; }
      setQ(a.data);
      report({ path: `/q/${id}`, community: a.data.community_id, kind: "q" });
      setAnswers(b.ok ? b.data : []);
      if (v.ok) setMv(v.data);
      if (m.ok) setMeId(m.data.id);
      setState("ok");
    });
    return () => ctl.abort();
  }, [id, version, report]);

  async function reply(e: React.FormEvent) {
    e.preventDefault();
    setErr(null);
    const r = await call<AnswerView>("POST", `/api/questions/${id}/answers`, { body_md: body }, { idempotencyKey: key.current });
    if (r.ok) { setAnswers((p) => [...p, r.data]); draft.clear(); key.current = newKey(); setSent(r.data.status === "pending"); }
    else setErr(r.status === 403 ? "Bạn không thể trả lời câu hỏi này (đã đóng hoặc tài khoản bị hạn chế)." : r.status === 429 ? "Bạn đăng quá nhanh, vui lòng thử lại sau." : r.message);
  }

  async function accept(answerId: string | null) {
    setAcceptErr(null);
    const r = answerId
      ? await call<void>("PUT", `/api/questions/${id}/accepted-answer`, { answer_id: answerId })
      : await call<void>("DELETE", `/api/questions/${id}/accepted-answer`);
    if (r.ok) setQ((p) => (p ? { ...p, accepted_answer_id: answerId } : p));
    else setAcceptErr(r.status === 403 ? "Bạn không có quyền chọn đáp án." : r.message);
  }

  if (state === "loading") return <ListSkeleton rows={3} label="Đang tải câu hỏi…" />;
  if (state === "notfound") return <p role="alert" className="mt-6">Không tìm thấy câu hỏi.</p>;
  if (state === "error" || !q) return <ErrorRetry message="Không thể tải câu hỏi." onRetry={() => { setState("loading"); setVersion((v) => v + 1); }} />;
  return (
    <article>
      <p className="mb-4 lg:hidden"><Link className="text-primary underline" to={`/c/${q.community_id}`}>← Danh sách câu hỏi</Link></p>
      <div className={`${cardCls} px-5 pt-5`}>
        <Byline id={q.author_id} name={q.author_name}>{relativeTime(q.created_at)}{q.status === "closed" ? " · Đã đóng" : ""}{q.status === "pending" ? " · Đang chờ duyệt (chỉ bạn và điều hành viên thấy)" : ""}{q.status === "hidden" ? " · Đã bị ẩn" : ""}</Byline>
        <h1 className={`${h1Cls} mt-4`}>{q.title}</h1>
        <Html html={q.body_html} />
        <Tags tags={q.tags} />
        <div className={`${barCls} mt-4`}>
          <Reaction target="questions" id={q.id} on={mv?.question === 1} n={q.score} text="Hữu ích" label="Hữu ích, câu hỏi này" onDone={(score, on) => { setQ({ ...q, score }); setMv((p) => (p ? { ...p, question: on ? 1 : 0 } : p)); }} />
          <CopyLink path={`/q/${q.id}`} />
          {meId !== null && meId !== q.author_id && <span className="ml-auto"><ReportButton kind="question" id={q.id} /></span>}
        </div>
        <Comments base={`/api/questions/${q.id}/comments`} />
      </div>
      <WatchControl kind="question" id={id} />
      {acceptErr && <p role="alert" className="mt-2 text-danger">{acceptErr}</p>}
      <h2 className={`${h2Cls} mt-7`}>{answers.length} câu trả lời</h2>
      {answers.map((a) => (
        <section key={a.id} aria-label={`Trả lời của ${a.author_name}`} className={`${cardCls} mt-3 px-5 pt-5 ${q.accepted_answer_id === a.id ? "!border-success" : ""}`}>
          <Byline id={a.author_id} name={a.author_name}>
            {relativeTime(a.created_at)}{a.status === "pending" ? " · Đang chờ duyệt" : ""}
            {q.accepted_answer_id === a.id && <strong className="ml-2 text-success">✓ Đáp án được chấp nhận</strong>}
          </Byline>
          <Html html={a.body_html} />
          <div className={`${barCls} mt-4`}>
            <Reaction target="answers" id={a.id} on={mv?.answers[a.id] === 1} n={a.score} text="Hữu ích" label="Hữu ích, câu trả lời này"
              onDone={(score, on) => { setAnswers((p) => p.map((x) => (x.id === a.id ? { ...x, score } : x))); setMv((p) => (p ? { ...p, answers: { ...p.answers, [a.id]: on ? 1 : 0 } } : p)); }} />
            {meId === q.author_id && (
              <Button type="button" variant="secondary" className="px-4" onClick={() => void accept(q.accepted_answer_id === a.id ? null : a.id)}>
                {q.accepted_answer_id === a.id ? "Bỏ chấp nhận" : "Chấp nhận đáp án"}
              </Button>
            )}
            {meId !== null && meId !== a.author_id && <span className="ml-auto"><ReportButton kind="answer" id={a.id} /></span>}
          </div>
          <Comments base={`/api/answers/${a.id}/comments`} />
        </section>
      ))}
      {q.status === "open" && (
        <form onSubmit={(e) => void reply(e)} className={`${cardCls} mt-6 p-4 lg:p-5`}>
          <Editor id="a-body" communityId={q.community_id} label="Câu trả lời của bạn" rows={4} value={body} onChange={setBody} describedBy="a-count" actions={(up) => <>
            <span id="a-count" className="text-xs text-muted">{body.length} ký tự{draft.savedAt ? " · đã lưu nháp trên trình duyệt này" : ""}</span>
            <Button type="submit" disabled={up}>Đăng trả lời</Button></>} />
          {sent && <p role="status" className="mt-2">Câu trả lời đang chờ điều hành viên duyệt; chỉ bạn và điều hành viên thấy cho đến khi được duyệt.</p>}
          {err && <p role="alert" className="mt-2 text-danger">{err}</p>}
        </form>
      )}
    </article>
  );
}
