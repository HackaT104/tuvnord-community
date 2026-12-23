use std::{
    collections::HashMap,
    hash::Hash,
    net::SocketAddr,
    sync::{Arc, Mutex, PoisonError},
};

use axum::http::HeaderMap;
use store::rate_limit::{self, Decision};

use crate::{AppState, error::AppError};

/// IP client: chỉ tin X-Forwarded-For (phần tử cuối, do Caddy đặt) khi `trust_proxy`; nếu không dùng địa chỉ kết nối.
pub fn client_ip(state: &AppState, headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    if state.trust_proxy
        && let Some(v) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(last) = v.rsplit(',').next()
    {
        return last.trim().to_string();
    }
    peer.map(|p| p.ip().to_string())
        .unwrap_or_else(|| "unknown".into())
}

pub async fn check(state: &AppState, bucket: &str, limit: (i32, i32)) -> Result<(), AppError> {
    match rate_limit::hit(state.db.pool(), bucket, limit.0, limit.1).await? {
        Decision::Allowed { .. } => Ok(()),
        Decision::Limited => Err(AppError::RateLimited {
            retry_after_secs: limit.1 as u32,
        }),
    }
}

/// Số việc đang chạy cùng lúc của mỗi khóa (người dùng, IP): một người không chiếm được hết phần chung.
/// Chỉ giữ các khóa đang có việc ⇒ bộ nhớ không tăng theo số người đã từng ghé.
#[derive(Clone)]
pub struct PerKey<K: Eq + Hash> {
    max: usize,
    running: Arc<Mutex<HashMap<K, usize>>>,
}
/// Trả chỗ khi drop.
pub struct Running<K: Eq + Hash>(PerKey<K>, K);

impl<K: Eq + Hash + Clone> PerKey<K> {
    pub fn new(max: usize) -> Self {
        Self {
            max,
            running: Arc::default(),
        }
    }
    /// None ⇒ khóa này đã dùng hết phần của mình.
    pub fn enter(&self, key: K) -> Option<Running<K>> {
        let mut m = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        let n = m.get(&key).copied().unwrap_or(0);
        if n >= self.max {
            return None;
        }
        m.insert(key.clone(), n + 1);
        Some(Running(self.clone(), key))
    }
}
impl<K: Eq + Hash> Drop for Running<K> {
    fn drop(&mut self) {
        let mut m = self
            .0
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = m.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::PerKey;

    #[test]
    fn one_key_cannot_take_the_share_of_another_and_slots_come_back() {
        let p = PerKey::new(2);
        let a = (p.enter("a").unwrap(), p.enter("a").unwrap());
        assert!(p.enter("a").is_none());
        let b = p.enter("b").unwrap();
        drop(a.0);
        let again = p.enter("a").unwrap();
        assert!(p.enter("a").is_none());
        drop((a.1, again, b));
        assert!(
            p.running.lock().unwrap().is_empty(),
            "không giữ khóa đã xong"
        );
    }
}
