//! Xem crates/api/build.rs: thiếu dòng này thì migration mới không được nhúng lại.
fn main() {
    println!("cargo:rerun-if-changed=../../migrations");
}
