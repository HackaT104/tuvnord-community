import { Button } from "@/components/ui/button";

/** Khung chờ: một thông báo `status` duy nhất cho trình đọc màn hình, các dòng giả ẩn khỏi cây truy cập. */
export function ListSkeleton({ rows = 5, label = "Đang tải…" }: { rows?: number; label?: string }) {
  return (
    <div role="status" aria-busy="true" className="mt-6">
      <span className="sr-only">{label}</span>
      <ul aria-hidden="true" className="grid gap-3">
        {Array.from({ length: rows }, (_, i) => (
          <li key={i} className="h-20 animate-pulse rounded-2xl border border-border bg-surface" />
        ))}
      </ul>
    </div>
  );
}

export function ErrorRetry({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <div role="alert" className="mt-6">
      <p className="text-danger">{message}</p>
      <Button type="button" variant="secondary" className="mt-2" onClick={onRetry}>Thử lại</Button>
    </div>
  );
}

export function Empty({ children }: { children: React.ReactNode }) {
  return <div className="mt-4 rounded-2xl border border-dashed border-border-strong p-6 text-muted">{children}</div>;
}
