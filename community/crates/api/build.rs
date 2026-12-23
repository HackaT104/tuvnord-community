//! `sqlx::migrate!` nhúng migration lúc biên dịch: thiếu dòng này, thêm/sửa migration KHÔNG làm test biên dịch lại và chúng
//! chạy với lược đồ cũ (đã gây xanh giả ở Phase 4 T1).
fn main() {
    println!("cargo:rerun-if-changed=../../migrations");
}
