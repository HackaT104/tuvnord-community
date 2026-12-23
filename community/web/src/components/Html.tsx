import { useEffect, useRef } from "react";
import { scanOf, scanText, watchScan } from "@/lib/scan";

/**
 * HTML đã được server sanitize (allow-list) trước khi lưu. Liên kết tới PDF được ghi thêm trạng thái quét virus: trạng thái đổi
 * theo thời gian nên không nằm trong HTML đã lưu. Máy chủ mới là nơi chặn tải; ở đây chỉ báo cho người đọc biết.
 */
export function Html({ html, className }: { html: string; className: string }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const stops = [...(box.current?.querySelectorAll<HTMLAnchorElement>('a[href^="/api/attachments/"]') ?? [])]
      .filter((a) => !a.querySelector("img"))
      .map((a) => {
        const id = a.getAttribute("href")!.slice("/api/attachments/".length);
        const note = document.createElement("span");
        note.className = "scan-note";
        note.setAttribute("role", "status");
        a.after(note);
        const show = () => {
          const t = scanText(scanOf(id));
          note.textContent = t && ` ${t}`;
          if (t) a.setAttribute("aria-disabled", "true"); else a.removeAttribute("aria-disabled");
        };
        const click = (e: Event) => { if (a.hasAttribute("aria-disabled")) e.preventDefault(); };
        a.addEventListener("click", click);
        show();
        const stop = watchScan(id, show);
        return () => { stop(); a.removeEventListener("click", click); a.removeAttribute("aria-disabled"); note.remove(); };
      });
    return () => stops.forEach((f) => f());
  }, [html]);
  return <div ref={box} className={className} dangerouslySetInnerHTML={{ __html: html }} />;
}
