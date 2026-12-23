import { useRef } from "react";
import { FileButton, FileList, useFiles } from "@/components/Files";
import { Icon } from "@/components/Icon";

const TOOLS = [
  ["bold", "In đậm", "**", "**"],
  ["list", "Danh sách", "\n- ", ""],
  ["quote", "Trích dẫn", "\n> ", ""],
  ["code", "Mã", "`", "`"],
  ["link", "Liên kết", "[", "](https://)"],
] as const;

/** Ô soạn Markdown bo tròn kèm hàng công cụ và tệp đính kèm. `actions` (hàm nhận cờ "đang tải tệp") nằm bên phải hàng công cụ (nháp, nút gửi). */
export function Editor({ id, label, communityId, value: md, onChange: setMd, rows, placeholder, describedBy, actions }: {
  id: string; label: React.ReactNode; communityId: string; value: string; onChange: (v: string) => void; rows: number; placeholder?: string; describedBy?: string; actions?: (uploading: boolean) => React.ReactNode;
}) {
  const box = useRef<HTMLTextAreaElement>(null);
  const files = useFiles(communityId, md, setMd);
  const value = files.text, onChange = files.setText;
  const insert = (before: string, after: string) => {
    const el = box.current;
    if (!el) return;
    const [a, b] = [el.selectionStart, el.selectionEnd];
    // Đầu ô thì không cần xuống dòng trước dấu danh sách/trích dẫn.
    const pre = a === 0 ? before.replace(/^\n/, "") : before;
    onChange(value.slice(0, a) + pre + value.slice(a, b) + after + value.slice(b));
    requestAnimationFrame(() => { el.focus(); el.setSelectionRange(a + pre.length, b + pre.length); });
  };
  return (
    <div {...files.drop}>
      <label htmlFor={id} className="mb-1.5 block text-sm font-medium">{label}</label>
      <textarea ref={box} id={id} required={files.files.length === 0} rows={rows} value={value} placeholder={placeholder} aria-describedby={describedBy} onChange={(e) => onChange(e.target.value)}
        className="field-sizing-content block max-h-[60vh] w-full rounded-xl border border-border-strong bg-surface px-4 py-3" style={{ minHeight: `${rows * 1.5 + 1.5}rem` }} />
      <FileList ctl={files} />
      <div className="mt-2 flex flex-wrap items-center gap-x-1 gap-y-2">
        <div role="group" aria-label="Định dạng Markdown" className="flex">
          {TOOLS.map(([icon, name, x, y]) => (
            <button key={icon} type="button" title={name} onClick={() => insert(x, y)} className="flex h-10 w-10 items-center justify-center rounded-lg text-muted hover:bg-soft hover:text-text pointer-coarse:h-11 pointer-coarse:w-11"><Icon name={icon} /><span className="sr-only">{name}</span></button>
          ))}
          <FileButton ctl={files} className="flex h-10 w-10 items-center justify-center rounded-lg text-muted hover:bg-soft hover:text-text pointer-coarse:h-11 pointer-coarse:w-11" />
        </div>
        <div className="ml-auto flex flex-wrap items-center justify-end gap-3">{actions?.(files.busy)}</div>
      </div>
    </div>
  );
}
