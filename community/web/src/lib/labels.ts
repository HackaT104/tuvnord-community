export const KIND_LABEL: Record<string, string> = { global: "Chung", course: "Khóa học", organization: "Doanh nghiệp" };
export const ROLE_LABEL: Record<string, string> = { member: "Thành viên", expert: "Chuyên gia", moderator: "Điều hành viên", admin: "Quản trị" };
export const members = (n: number) => `${n.toLocaleString("vi-VN")} thành viên`;
export const describe = (c: { kind: string; role: string; access: string }) =>
  `${KIND_LABEL[c.kind] ?? c.kind} · ${ROLE_LABEL[c.role] ?? c.role}${c.access === "readonly" ? " · Chỉ đọc" : ""}`;
