import type { ChatMessage } from "@/lib/api";

/** Khớp services::chat::REACTIONS. Emoji lấy từ font hệ thống, không tải từ ngoài. */
export const REACTIONS = [
  ["like", "👍", "Thích"], ["love", "❤️", "Yêu thích"], ["laugh", "😄", "Vui"],
  ["celebrate", "🎉", "Chúc mừng"], ["thanks", "🙏", "Cảm ơn"], ["eyes", "👀", "Đang xem"],
] as const;
type React = (emoji: string, on: boolean) => void;

/** Các reaction đã có dưới bong bóng; bấm để thả hoặc bỏ. */
export function ReactionBar({ m, readonly, onReact }: { m: ChatMessage; readonly: boolean; onReact: React }) {
  if (m.reactions.length === 0) return null;
  return (
    <ul aria-label="Reaction" className="flex flex-wrap gap-1 pt-1">
      {m.reactions.map((r) => {
        const [, icon, label] = REACTIONS.find((x) => x[0] === r.emoji) ?? ["", "?", r.emoji];
        const more = r.count - r.names.length;
        const who = r.names.join(", ") + (more > 0 ? ` và ${more} người khác` : "");
        return (
          <li key={r.emoji}>
            <button type="button" disabled={readonly} aria-pressed={r.mine} title={`${label}: ${who}`} onClick={() => onReact(r.emoji, !r.mine)}
              className={`flex h-7 items-center gap-1 rounded-full border px-2 text-sm pointer-coarse:h-11 pointer-coarse:px-3 ${r.mine ? "border-primary bg-tint font-semibold text-primary" : "border-border bg-surface text-muted enabled:hover:bg-soft"}`}>
              <span aria-hidden="true">{icon}</span><span aria-hidden="true">{r.count}</span>
              <span className="sr-only">{label}, {r.count} người: {who}</span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

export function ReactionPicker({ m, onReact }: { m: ChatMessage; onReact: React }) {
  return (
    <div role="group" aria-label="Thả reaction" className="flex flex-wrap rounded-3xl border border-border bg-surface p-0.5">
      {REACTIONS.map(([key, icon, label]) => {
        const mine = m.reactions.some((r) => r.emoji === key && r.mine);
        return (
          <button key={key} type="button" title={label} aria-pressed={mine} onClick={() => onReact(key, !mine)}
            className={`flex h-10 w-10 items-center justify-center rounded-full text-xl hover:bg-soft pointer-coarse:h-11 ${mine ? "bg-tint" : ""}`}>
            <span aria-hidden="true">{icon}</span><span className="sr-only">{label}</span>
          </button>
        );
      })}
    </div>
  );
}
