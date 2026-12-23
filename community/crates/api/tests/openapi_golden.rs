#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `openapi.json` (gốc workspace) phải khớp mã. Cập nhật: UPDATE_OPENAPI=1 cargo test -p community-api --test openapi_golden
#[test]
fn openapi_json_is_up_to_date() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../openapi.json");
    let spec = community_api::openapi::spec_json();
    if std::env::var("UPDATE_OPENAPI").is_ok() {
        std::fs::write(path, &spec).unwrap();
        return;
    }
    let committed =
        std::fs::read_to_string(path).expect("thiếu openapi.json; chạy với UPDATE_OPENAPI=1");
    assert_eq!(
        committed, spec,
        "openapi.json lỗi thời; chạy UPDATE_OPENAPI=1 cargo test -p community-api --test openapi_golden"
    );
    // operationId phải duy nhất (client sinh mã dựa vào đó).
    let v: serde_json::Value = serde_json::from_str(&spec).unwrap();
    let mut ids = std::collections::HashSet::new();
    for (_, item) in v["paths"].as_object().unwrap() {
        for (_, op) in item.as_object().unwrap() {
            let id = op["operationId"].as_str().expect("thiếu operationId");
            assert!(ids.insert(id.to_string()), "operationId trùng: {id}");
        }
    }
    // Bảo đảm mọi route nghiệp vụ trong router đều có trong spec.
    for p in [
        "/healthz",
        "/readyz",
        "/api/me",
        "/api/logout",
        "/api/communities/{id}/questions",
        "/api/questions/{id}",
    ] {
        assert!(spec.contains(&format!("\"{p}\"")), "thiếu {p}");
    }
}
