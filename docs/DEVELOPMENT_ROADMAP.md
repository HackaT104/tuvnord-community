# DEVELOPMENT ROADMAP (Proposed)

Không có ước lượng thời gian: chưa có dữ liệu năng suất; ước lượng sẽ đưa ra sau Phase 2 dựa trên vận tốc thực tế.

| Pha | Nội dung | Điều kiện hoàn thành |
|---|---|---|
| P1 (xong) | Nghiên cứu, REA, feature matrix | Gate 2 |
| P2 | Nền tảng: workspace, CI, DB+migrations, identity/session, SSO với mock LMS, policy+RLS, test cô lập | test tích hợp RLS qua pool SQLx; `cargo audit/deny` sạch |
| P3 | Q&A + Forum + search + moderation + notify + frontend lõi | e2e luồng chính; a11y AA; seed giả |
| P4 | Chat realtime, uploads | test tải hub, đo RAM |
| P5 (kế hoạch: `PHASE5_STAGING_PLAN.md`) | Staging (không phải VPS production), pentest, benchmark, diễn tập backup/restore/rollback | số đo thực thay giá trị khởi điểm |
| P6 | Triển khai VPS | **chỉ sau GATE 5 + duyệt riêng** |

Rủi ro chính: RAM VPS; thay đổi LMS cho SSO; chất lượng tìm kiếm tiếng Việt; backup LMS đang không chạy (Phase 0).
