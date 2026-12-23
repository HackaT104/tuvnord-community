import { useEffect, useLayoutEffect, useRef, useState, type ClipboardEvent, type DragEvent } from "react";
import { Icon } from "@/components/Icon";
import { ACCEPT, discardFile, fileUrl, joinFiles, MAX_FILES, splitFiles, uploadFile, type FileRef } from "@/lib/files";
import { scanText, useScan } from "@/lib/scan";

/** Tách phần chữ và tệp của một ô soạn Markdown, kèm việc tải tệp lên. */
export function useFiles(communityId: string, value: string, onChange: (md: string) => void) {
  const { text, files } = splitFiles(value);
  const [waiting, setWaiting] = useState<string[]>([]);
  const [errs, setErrs] = useState<string[]>([]);
  // Người dùng vẫn gõ trong lúc tệp đang tải: ghép vào nội dung mới nhất, không phải nội dung lúc chọn tệp.
  const latest = useRef({ value, onChange });
  // Layout effect, không phải effect thường: effect thường chạy trễ sau commit, có thể ghi đè bằng nội dung cũ khi hai tệp tải
  // xong sát nhau, và một tệp biến mất khỏi ô soạn.
  useLayoutEffect(() => { latest.current = { value, onChange }; });
  const alive = useRef(false);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  const put = (md: string) => { latest.current.value = md; latest.current.onChange(md); };

  async function add(list: Iterable<File>) {
    const room = MAX_FILES - files.length - waiting.length;
    const all = [...list];
    const some = all.slice(0, Math.max(room, 0));
    setErrs(all.length > some.length ? [`Tối đa ${MAX_FILES} tệp trong một bài`] : []);
    setWaiting((w) => [...w, ...some.map((x) => x.name)]);
    // Lần lượt từng tệp: giữ đúng thứ tự đã chọn và không chiếm hết băng thông.
    for (const file of some) {
      const r = await uploadFile(communityId, file);
      setWaiting((w) => { const i = w.indexOf(file.name); return w.filter((_, j) => j !== i); });
      // Đã rời ô soạn (đổi chủ đề, đổi cộng đồng): bỏ tệp thay vì chèn vào nơi khác.
      if (!alive.current) { if (r.ok) discardFile(r.data.id); return; }
      if (!r.ok) { setErrs((e) => [...e, `${file.name}: ${r.message}`]); continue; }
      const cur = splitFiles(latest.current.value);
      put(joinFiles(cur.text, [...cur.files, { id: r.data.id, name: r.data.name, image: r.data.kind === "image" }]));
    }
  }
  const remove = (f: FileRef) => { put(joinFiles(text, files.filter((x) => x.id !== f.id))); discardFile(f.id); };
  return {
    text, files, waiting, errs, add, remove,
    busy: waiting.length > 0,
    setText: (t: string) => { setErrs([]); onChange(joinFiles(t, files)); },
    /** Gắn vào khung bao quanh ô nhập: nhận tệp dán và tệp thả vào. */
    drop: {
      onPaste: (e: ClipboardEvent) => { if (e.clipboardData.files.length) { e.preventDefault(); void add(e.clipboardData.files); } },
      onDragOver: (e: DragEvent) => { if (e.dataTransfer.types.includes("Files")) e.preventDefault(); },
      onDrop: (e: DragEvent) => { if (e.dataTransfer.files.length) { e.preventDefault(); void add(e.dataTransfer.files); } },
    },
  };
}
type Ctl = ReturnType<typeof useFiles>;

export function FileButton({ ctl, className }: { ctl: Ctl; className: string }) {
  const box = useRef<HTMLInputElement>(null);
  return (
    <>
      <input ref={box} type="file" multiple hidden accept={ACCEPT} onChange={(e) => { if (e.target.files) void ctl.add([...e.target.files]); e.target.value = ""; }} />
      <button type="button" title="Đính kèm ảnh hoặc PDF (tối đa 5 MB)" onClick={() => box.current?.click()} className={className}><Icon name="clip" /><span className="sr-only">Đính kèm ảnh hoặc PDF</span></button>
    </>
  );
}

function ScanNote({ id }: { id: string }) {
  const s = useScan(id);
  const t = s === "pending" ? "Đang kiểm tra an toàn, bạn vẫn đăng được" : scanText(s);
  return <span role="status" className={`block text-xs ${s === "pending" ? "text-muted" : "text-danger"}`}>{t}</span>;
}

export function FileList({ ctl }: { ctl: Ctl }) {
  const { files, waiting, errs } = ctl;
  return (
    <>
      {files.length + waiting.length > 0 && (
        <ul aria-label="Tệp đính kèm" className="my-2 flex flex-wrap gap-2">
          {files.map((f) => (
            <li key={f.id} className="flex max-w-full items-center gap-2 rounded-xl border border-border bg-surface p-1 text-sm">
              {f.image ? <img src={fileUrl(f.id)} alt="" className="h-11 w-11 rounded-lg bg-soft object-cover" /> : <span className="flex h-11 w-11 items-center justify-center rounded-lg bg-soft text-muted"><Icon name="file" /></span>}
              <span className="min-w-0 max-w-48"><span className="block truncate" title={f.name}>{f.name}</span>{!f.image && <ScanNote id={f.id} />}</span>
              <button type="button" onClick={() => ctl.remove(f)} className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-soft hover:text-text pointer-coarse:h-11 pointer-coarse:w-11"><Icon name="close" className="h-4 w-4" /><span className="sr-only">Bỏ tệp {f.name}</span></button>
            </li>
          ))}
          {waiting.map((n, i) => <li key={`${n}-${i}`} className="flex min-h-13 max-w-full items-center rounded-xl border border-dashed border-border-strong px-3 text-sm text-muted"><span className="truncate">Đang tải lên {n}…</span></li>)}
        </ul>
      )}
      <p role="status" className="sr-only">{waiting.length > 0 ? `Đang tải lên ${waiting.length} tệp` : files.length > 0 ? `Có ${files.length} tệp đính kèm` : ""}</p>
      {errs.length > 0 && <div role="alert" className="my-2 text-sm text-danger">{errs.map((e, i) => <p key={i}>{e}</p>)}</div>}
    </>
  );
}
