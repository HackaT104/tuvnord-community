import audit from "@/assets/covers/audit-team.webp";
import carbon from "@/assets/covers/carbon-management.webp";
import esg from "@/assets/covers/esg-sustainability.webp";
import talk from "@/assets/covers/expert-talk-carbon.webp";
import safety from "@/assets/covers/health-safety.webp";
import iso from "@/assets/covers/iso-management-systems.webp";

/** Ảnh minh họa khi cộng đồng không có `cover_url` (chưa có ảnh ở LMS, cộng đồng chung): chọn theo từ khóa trong tên, không khớp thì cố định theo id. */
const RULES: [RegExp, string][] = [
  [/carbon|khí nhà kính|phát thải|14064/i, carbon],
  [/esg|bền vững|môi trường|năng lượng|14001|50001/i, esg],
  [/an toàn lao động|an toàn vệ sinh|sức khỏe|hse|45001|safety/i, safety],
  [/đánh giá viên|chuyên gia đánh giá|audit|19011/i, audit],
  [/iso|iec|tiêu chuẩn|quản lý/i, iso],
];
const REST = [audit, talk, iso, esg, safety, carbon];

export function coverOf(c: { id: string; name: string }): string {
  const hit = RULES.find(([re]) => re.test(c.name));
  if (hit) return hit[1];
  let h = 0;
  for (const x of c.id) h = (h * 31 + x.charCodeAt(0)) >>> 0;
  return REST[h % REST.length];
}
