import { useEffect, useId, useRef, useState, type RefObject, type TextareaHTMLAttributes } from "react";
import { Initials } from "@/components/Initials";
import { call } from "@/lib/api";
import { decode, encode, matches, queryAt, type Pick } from "@/lib/mention";

type Hit = { id: string; display_name: string };
type Props = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "value" | "onChange"> & {
  /** Markdown đầy đủ (gồm cú pháp mention); ô nhập chỉ hiện `@Tên`. */
  value: string; onChange: (md: string) => void; communityId: string; me: string; inputRef: RefObject<HTMLTextAreaElement | null>;
};

/** Ô nhập có gợi ý khi gõ `@` + 2 chữ cái: ↑ ↓ để chọn, Enter hoặc Tab để chèn, Esc để đóng. */
export function MentionInput({ value, onChange, communityId, me, inputRef, onKeyDown, ...rest }: Props) {
  const [s, setS] = useState(() => ({ md: value, ...decode(value) }));
  if (s.md !== value) setS({ md: value, ...decode(value) }); // đổi từ ngoài: gửi xong, nạp nháp
  const [at, setAt] = useState<{ q: string; from: number } | null>(null);
  const [found, setFound] = useState<{ q: string; hits: Hit[] }>({ q: "", hits: [] });
  const [sel, setSel] = useState(0);
  const caret = useRef<number | null>(null);
  const listId = useId();
  const q = at?.q ?? null;

  useEffect(() => {
    if (q === null) return;
    const ctl = new AbortController();
    const t = setTimeout(() => {
      void call<Hit[]>("GET", `/api/communities/${communityId}/members/suggest?q=${encodeURIComponent(q)}`, undefined, { signal: ctl.signal }).then((r) => {
        if (ctl.signal.aborted) return;
        setFound(r.ok ? { q, hits: r.data.filter((h) => h.id !== me) } : { q: "", hits: [] });
        setSel(0);
      });
    }, 200);
    return () => { clearTimeout(t); ctl.abort(); };
  }, [q, communityId, me]);
  // Sau khi chèn tên, đặt con trỏ ngay sau tên (React đưa con trỏ về cuối ô khi giá trị đổi).
  useEffect(() => {
    if (caret.current === null) return;
    inputRef.current?.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  });

  // Đang gõ tiếp thì giữ gợi ý cũ nhưng lọc lại ngay: Enter không bao giờ chèn một tên không khớp chữ đang gõ.
  const hits = q !== null && q.startsWith(found.q) && found.q ? found.hits.filter((h) => matches(h.display_name, q)) : [];
  // `@Tên` bị sửa hoặc xóa thì không còn là mention.
  const update = (text: string, picks: Pick[]) => { const md = encode(text, picks); setS({ md, text, picks: decode(md).picks }); onChange(md); };
  const look = (el: HTMLTextAreaElement, picks = s.picks) => {
    const n = el.selectionStart === el.selectionEnd ? queryAt(el.value, el.selectionStart, picks) : null;
    // Từ khóa ngắn hơn đã không có ai thì dài hơn cũng không: khỏi hỏi máy chủ theo từng phím của câu bình thường.
    setAt(n && found.q && found.hits.length === 0 && n.q.startsWith(found.q) ? null : n);
  };
  const choose = (h: Hit) => {
    if (!at) return;
    const end = at.from + 1 + at.q.length;
    const head = `${s.text.slice(0, at.from)}@${h.display_name} `;
    // Chèn đúng vị trí theo thứ tự xuất hiện để người trùng tên không bị lẫn.
    const before = decode(encode(s.text.slice(0, at.from), s.picks)).picks.length;
    caret.current = head.length;
    update(head + s.text.slice(end).replace(/^ /, ""), [...s.picks.slice(0, before), { id: h.id, name: h.display_name }, ...s.picks.slice(before)]);
    setAt(null);
    inputRef.current?.focus();
  };
  const open = hits.length > 0;
  const cur = Math.min(sel, hits.length - 1);
  return (
    <div className="relative min-w-0 flex-1">
      <textarea {...rest} value={s.text} aria-autocomplete="list" aria-controls={open ? listId : undefined} aria-activedescendant={open ? `${listId}-${cur}` : undefined}
        ref={inputRef}
        onChange={(e) => { update(e.target.value, s.picks); look(e.target); }}
        onSelect={(e) => look(e.currentTarget)} onBlur={() => setAt(null)}
        onKeyDown={(e) => {
          const ime = e.nativeEvent.isComposing || e.keyCode === 229;
          if (open && !ime) {
            const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
            if (step) { e.preventDefault(); setSel((cur + step + hits.length) % hits.length); return; }
            if ((e.key === "Enter" && !e.shiftKey) || (e.key === "Tab" && !e.shiftKey)) { e.preventDefault(); choose(hits[cur]); return; }
            if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setAt(null); return; }
          }
          onKeyDown?.(e);
        }} />
      {open && (
        <ul id={listId} role="listbox" aria-label="Gợi ý người để nhắc tên" className="absolute bottom-full left-0 z-20 mb-2 max-h-72 w-72 max-w-full overflow-y-auto rounded-2xl border border-border bg-surface p-1.5 shadow-lg">
          {hits.map((h, i) => (
            // onMouseDown giữ tiêu điểm ở ô nhập.
            <li key={h.id} id={`${listId}-${i}`} role="option" aria-selected={i === cur} onMouseDown={(e) => e.preventDefault()} onClick={() => choose(h)}
              className={`flex min-h-11 cursor-pointer items-center gap-2.5 rounded-xl px-2 py-1 ${i === cur ? "bg-tint" : "hover:bg-soft"}`}>
              <Initials id={h.id} name={h.display_name} /><span className="min-w-0 break-words">{h.display_name}</span>
            </li>
          ))}
        </ul>
      )}
      <p role="status" className="sr-only">{open ? `${hits.length} gợi ý. Mũi tên lên xuống để chọn, Enter để chèn.` : ""}</p>
    </div>
  );
}
