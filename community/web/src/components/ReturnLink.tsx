import { Link, useNavigate } from "react-router-dom";
import { cameFrom } from "@/lib/trail";

/**
 * Liên kết về danh sách ở đầu trang một bài. Trang ngay trước là chính danh sách đó thì lùi một bước như nút Back
 * (còn nguyên vị trí cuộn, bộ lọc, các mục đã tải); đến từ nơi khác thì mở danh sách. Vẫn là liên kết thật nên mở thẻ mới được.
 */
export function ReturnLink({ to, children }: { to: string; children: React.ReactNode }) {
  const nav = useNavigate();
  return (
    <Link to={to} className="text-primary underline" onClick={(e) => {
      if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || cameFrom()?.split("?")[0] !== to) return;
      e.preventDefault();
      void nav(-1);
    }}>{children}</Link>
  );
}
