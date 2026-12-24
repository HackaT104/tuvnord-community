import { useEffect, useId, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { ErrorRetry, ListSkeleton } from "@/components/States";
import { Button } from "@/components/ui/button";
import { cardCls, fieldCls, h1Cls, h2Cls, Page } from "@/components/ui/kit";
import { call, type ApiResult, type CategoryView, type ManagedCommunity } from "@/lib/api";

const POSTING = [
  ["everyone", "Mọi thành viên"],
  ["experts", "Chuyên gia, giảng viên và quản trị"],
  ["staff", "Chỉ giảng viên và quản trị"],
] as const;
const postingText = (p: string) => POSTING.find(([v]) => v === p)?.[1] ?? p;

/** Có quản trị cộng đồng nào không: hỏi API, không đoán quyền ở client. */
export function useManages(): boolean {
  const [yes, setYes] = useState(false);
  useEffect(() => {
    const ctl = new AbortController();
    void call<ManagedCommunity[]>("GET", "/api/categories", undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted) setYes(r.ok && r.data.length > 0); });
    return () => ctl.abort();
  }, []);
  return yes;
}

function problem(r: Extract<ApiResult<unknown>, { ok: false }>, action: "save" | "delete"): string {
  if (r.status === 409) return action === "save" ? "Cộng đồng này đã có chuyên mục tên đó." : "Không xóa được: chuyên mục đã có bài, hoặc là chuyên mục cuối cùng.";
  if (r.status === 403) return "Bạn không còn quyền quản lý chuyên mục của cộng đồng này.";
  if (r.status === 404) return "Chuyên mục này không còn nữa. Hãy tải lại trang.";
  if (r.status === 422) return "Tên chuyên mục phải từ 1 đến 60 ký tự.";
  if (r.status === 429) return "Bạn thao tác quá nhanh. Hãy đợi một phút.";
  return "Không lưu được. Hãy thử lại.";
}

export function CategoriesPage() {
  const [all, setAll] = useState<ManagedCommunity[] | "error" | null>(null);
  const [version, setVersion] = useState(0);
  const [params, setParams] = useSearchParams();
  const [said, setSaid] = useState("");
  useEffect(() => {
    const ctl = new AbortController();
    void call<ManagedCommunity[]>("GET", "/api/categories", undefined, { signal: ctl.signal }).then((r) => { if (!ctl.signal.aborted) setAll(r.ok ? r.data : "error"); });
    return () => ctl.abort();
  }, [version]);
  const title = <h1 id="cat-title" className={h1Cls}>Quản lý chuyên mục</h1>;

  if (all === null) return <Page labelledby="cat-title">{title}<ListSkeleton label="Đang tải chuyên mục…" /></Page>;
  if (all === "error") return <Page labelledby="cat-title">{title}<ErrorRetry message="Không thể tải chuyên mục." onRetry={() => { setAll(null); setVersion((v) => v + 1); }} /></Page>;
  const c = all.find((x) => x.id === params.get("c")) ?? all[0];
  if (!c) return <Page labelledby="cat-title">{title}<p role="alert" className="mt-4 text-danger">Bạn không quản trị cộng đồng nào.</p></Page>;

  const put = (categories: CategoryView[], text: string) => { setAll(all.map((x) => (x.id === c.id ? { ...x, categories } : x))); setSaid(text); };
  return (
    <Page labelledby="cat-title">
      {title}
      <p className="mt-1 text-sm text-muted">Chuyên mục chia các bài thảo luận trong Diễn đàn. Hỏi &amp; Đáp và Trò chuyện không dùng chuyên mục.</p>
      <label htmlFor="cat-in" className="mt-5 mb-1.5 block text-sm font-medium">Cộng đồng</label>
      <select id="cat-in" value={c.id} onChange={(e) => { setSaid(""); setParams({ c: e.target.value }, { replace: true }); }} className={`${fieldCls} min-h-11 w-full px-3`}>
        {all.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
      </select>
      <p role="status" className={said ? "mt-4 text-sm text-success" : "sr-only"}>{said}</p>
      <div key={c.id}>
        <h2 className={`${h2Cls} mt-6`}>Chuyên mục hiện có</h2>
        <ul aria-label="Chuyên mục" className={`${cardCls} mt-3 divide-y divide-border`}>
          {c.categories.map((k) => (
            <Item key={k.id} cat={k} only={c.categories.length === 1}
              onSaved={(n) => put(c.categories.map((x) => (x.id === n.id ? n : x)), `Đã lưu chuyên mục "${n.name}".`)}
              onDeleted={() => put(c.categories.filter((x) => x.id !== k.id), `Đã xóa chuyên mục "${k.name}".`)} />
          ))}
        </ul>
        <Create key={c.categories.length} community={c.id} onCreated={(n) => put([...c.categories, n], `Đã tạo chuyên mục "${n.name}".`)} />
      </div>
    </Page>
  );
}

function Fields({ name, posting, setName, setPosting, focus }: { name: string; posting: string; setName: (v: string) => void; setPosting: (v: string) => void; focus?: boolean }) {
  const id = useId();
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => { if (focus) box.current?.focus(); }, [focus]);
  return (
    <div className="grid gap-4 sm:grid-cols-2">
      <div><label htmlFor={`${id}n`} className="mb-1.5 block text-sm font-medium">Tên chuyên mục</label>
        <input ref={box} id={`${id}n`} required maxLength={60} value={name} onChange={(e) => setName(e.target.value)} className={`${fieldCls} min-h-11 w-full px-3`} /></div>
      <div><label htmlFor={`${id}p`} className="mb-1.5 block text-sm font-medium">Ai được mở thảo luận</label>
        <select id={`${id}p`} value={posting} onChange={(e) => setPosting(e.target.value)} className={`${fieldCls} min-h-11 w-full px-3`}>{POSTING.map(([v, t]) => <option key={v} value={v}>{t}</option>)}</select></div>
    </div>
  );
}

function Create({ community, onCreated }: { community: string; onCreated: (c: CategoryView) => void }) {
  const [name, setName] = useState("");
  const [posting, setPosting] = useState("everyone");
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <form aria-labelledby="cat-new" className={`${cardCls} mt-6 p-5`} onSubmit={(e) => {
      e.preventDefault();
      if (busy) return;
      setBusy(true); setErr("");
      void call<CategoryView>("POST", `/api/communities/${community}/categories`, { name: name.trim(), posting }).then((r) => {
        setBusy(false);
        if (r.ok) onCreated(r.data); else setErr(problem(r, "save"));
      });
    }}>
      <h2 id="cat-new" className={`${h2Cls} mb-4`}>Thêm chuyên mục</h2>
      <Fields name={name} posting={posting} setName={setName} setPosting={setPosting} />
      {err && <p role="alert" className="mt-3 text-sm text-danger">{err}</p>}
      <Button type="submit" className="mt-4" disabled={busy || !name.trim()}>{busy ? "Đang tạo…" : "Tạo chuyên mục"}</Button>
    </form>
  );
}

function Item({ cat, only, onSaved, onDeleted }: { cat: CategoryView; only: boolean; onSaved: (c: CategoryView) => void; onDeleted: () => void }) {
  const [mode, setMode] = useState<"view" | "edit" | "delete">("view");
  const [name, setName] = useState(cat.name);
  const [posting, setPosting] = useState(cat.posting);
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  const editBtn = useRef<HTMLButtonElement>(null);
  const back = useRef(false);
  // Đóng biểu mẫu thì trả focus về nút đã mở nó.
  useEffect(() => { if (mode === "view" && back.current) { back.current = false; editBtn.current?.focus(); } }, [mode]);
  const close = () => { back.current = true; setErr(""); setMode("view"); };

  if (mode === "edit") return (
    <li className="p-5">
      <form aria-label={`Sửa chuyên mục ${cat.name}`} onSubmit={(e) => {
        e.preventDefault();
        if (busy) return;
        setBusy(true); setErr("");
        void call<CategoryView>("PATCH", `/api/categories/${cat.id}`, { name: name.trim(), posting }).then((r) => {
          setBusy(false);
          if (r.ok) { onSaved(r.data); close(); } else setErr(problem(r, "save"));
        });
      }}>
        <Fields name={name} posting={posting} setName={setName} setPosting={setPosting} focus />
        <p className="mt-3 text-sm text-muted">Bài đã đăng giữ nguyên, mọi thành viên vẫn đọc và trả lời được.</p>
        {err && <p role="alert" className="mt-3 text-sm text-danger">{err}</p>}
        <div className="mt-4 flex flex-wrap gap-2">
          <Button type="submit" disabled={busy || !name.trim()}>{busy ? "Đang lưu…" : "Lưu"}</Button>
          <Button type="button" variant="secondary" onClick={close}>Hủy</Button>
        </div>
      </form>
    </li>
  );
  return (
    <li className="flex flex-wrap items-center gap-3 p-5">
      <div className="min-w-0 flex-1 basis-52"><p className="break-words font-semibold">{cat.name}</p><p className="text-sm text-muted">{postingText(cat.posting)}</p></div>
      {mode === "view" ? (
        <div className="flex gap-2">
          <Button ref={editBtn} type="button" variant="secondary" aria-label={`Sửa ${cat.name}`} onClick={() => { setName(cat.name); setPosting(cat.posting); setMode("edit"); }}>Sửa</Button>
          {!only && <Button type="button" variant="secondary" aria-label={`Xóa ${cat.name}`} onClick={() => setMode("delete")}>Xóa</Button>}
        </div>
      ) : (
        <div role="group" aria-label={`Xác nhận xóa ${cat.name}`} className="flex flex-wrap items-center gap-2">
          <span className="text-sm">Xóa chuyên mục này?</span>
          <Button type="button" disabled={busy} onClick={() => {
            setBusy(true); setErr("");
            void call("DELETE", `/api/categories/${cat.id}`).then((r) => { setBusy(false); if (r.ok) onDeleted(); else setErr(problem(r, "delete")); });
          }}>Xóa</Button>
          <Button type="button" variant="secondary" autoFocus onClick={close}>Hủy</Button>
        </div>
      )}
      {err && <p role="alert" className="basis-full text-sm text-danger">{err}</p>}
    </li>
  );
}
