//! Quét virus PDF theo đợt (D11). Chạy thành tiến trình riêng: `clamscan` cần khoảng 1 GB RAM trong vài giây và phải đọc
//! tệp không tin cậy, nên không nằm chung với API.
//!
//! Bất biến: chỉ câu trả lời "OK" rõ ràng của ClamAV mới mở khóa tệp. Mọi trường hợp khác (lỗi, hết giờ, bị giết, thiếu
//! dòng kết quả) giữ tệp ở trạng thái chờ và thử lại.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime},
};

use serde_json::json;
use sqlx::PgPool;
use store::outbox;
use uuid::Uuid;

/// Số tệp mỗi lần gọi `clamscan`.
const BATCH: i64 = 50;
/// Bộ mẫu cũ hơn chừng này ngày thì cảnh báo.
const STALE_DAYS: u64 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Clean,
    /// (trạng thái trong DB, tên mẫu)
    Blocked(&'static str, String),
}

pub struct ClamScan {
    pub bin: PathBuf,
    pub db: PathBuf,
    /// Khóa dùng chung với freshclam: cả hai cùng nạp bộ mẫu thì cần gấp đôi RAM.
    pub lock: Option<PathBuf>,
    /// Trần thời gian một lượt = `startup` (nạp bộ mẫu) + `per_file` cho mỗi tệp.
    pub startup: Duration,
    pub per_file: Duration,
}

impl ClamScan {
    /// Tệp không có trong kết quả = chưa quét được. `Ok(None)` = khóa đang bị giữ, lần sau thử lại.
    pub async fn scan(
        &self,
        files: &[PathBuf],
    ) -> std::io::Result<Option<HashMap<PathBuf, Verdict>>> {
        let _guard = match &self.lock {
            None => None,
            Some(p) => {
                let f = std::fs::File::options().create(true).append(true).open(p)?;
                match f.try_lock() {
                    Ok(()) => Some(f),
                    Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
                    Err(std::fs::TryLockError::Error(e)) => return Err(e),
                }
            }
        };
        let mut cmd = tokio::process::Command::new(&self.bin);
        cmd.arg("--database")
            .arg(&self.db)
            .args([
                "--stdout",
                "--no-summary",
                "--max-filesize=25M",
                "--max-scansize=100M",
                "--max-scantime=20000",
                // Vượt giới hạn hoặc có mật khẩu nghĩa là không đọc hết được: mặc định ClamAV coi là "OK".
                "--alert-exceeds-max=yes",
                "--alert-encrypted=yes",
            ])
            .args(files)
            // Tiến trình đọc tệp lạ không cần biết mật khẩu database của ta.
            .env_clear()
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let limit = self.startup + self.per_file * files.len() as u32;
        let out = tokio::time::timeout(limit, cmd.output())
            .await
            .map_err(|_| std::io::Error::other("clamscan quá thời gian"))??;
        // 0 = sạch, 1 = có tệp bị chặn, 2 = có lỗi (các dòng kết quả vẫn dùng được). Khác = bị giết hoặc sập.
        if !matches!(out.status.code(), Some(0..=2)) {
            return Err(std::io::Error::other(format!(
                "clamscan dừng bất thường: {}",
                out.status
            )));
        }
        Ok(Some(parse(&String::from_utf8_lossy(&out.stdout), files)))
    }

    /// Tuổi của bộ mẫu `daily` tính theo ngày; None nếu không có.
    pub fn db_age_days(&self) -> Option<u64> {
        ["daily.cld", "daily.cvd"]
            .iter()
            .filter_map(|n| std::fs::metadata(self.db.join(n)).ok()?.modified().ok())
            .max()
            .map(|t| {
                SystemTime::now()
                    .duration_since(t)
                    .unwrap_or_default()
                    .as_secs()
                    / 86_400
            })
    }
}

/// Mỗi dòng: `<đường dẫn>: OK` hoặc `<đường dẫn>: <tên mẫu> FOUND`.
fn parse(out: &str, files: &[PathBuf]) -> HashMap<PathBuf, Verdict> {
    let mut found = HashMap::new();
    for line in out.lines() {
        let Some((path, rest)) = line.rsplit_once(": ") else {
            continue;
        };
        let path = Path::new(path);
        if !files.iter().any(|f| f == path) {
            continue;
        }
        let v = if rest == "OK" {
            Verdict::Clean
        } else if let Some(name) = rest.strip_suffix(" FOUND") {
            let state = if name.starts_with("Heuristics.Encrypted.") {
                "encrypted"
            } else if name.starts_with("Heuristics.Limits.Exceeded") {
                "unscannable"
            } else {
                "infected"
            };
            Verdict::Blocked(state, name.chars().take(200).collect())
        } else {
            continue;
        };
        // Một tệp có nhiều dòng: "OK" không được ghi đè kết quả chặn, và virus quan trọng hơn mật khẩu.
        match found.get(path) {
            Some(Verdict::Blocked("infected", _)) => {}
            Some(Verdict::Blocked(..)) if !matches!(v, Verdict::Blocked("infected", _)) => {}
            _ => {
                found.insert(path.to_path_buf(), v);
            }
        }
    }
    found
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub clean: usize,
    pub blocked: usize,
    pub failed: usize,
}

/// Lấy việc: mọi tệp mới, gộp một lượt; không có thì MỘT tệp từng hỏng đã tới hạn thử lại. Tệp từng hỏng luôn quét riêng,
/// vì một tệp làm `clamscan` sập sẽ kéo hỏng cả lượt. Chờ giữa hai lần thử: 1, 2, 3… tối đa 60 phút.
async fn next(db: &PgPool) -> Result<Vec<Uuid>, sqlx::Error> {
    let fresh: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM attachments WHERE scan = 'pending' AND scan_attempts = 0 ORDER BY created_at LIMIT $1",
    )
    .bind(BATCH)
    .fetch_all(db)
    .await?;
    if !fresh.is_empty() {
        return Ok(fresh);
    }
    sqlx::query_scalar(
        "SELECT id FROM attachments WHERE scan = 'pending' AND scan_attempts > 0
           AND scanned_at < now() - make_interval(mins => least(scan_attempts, 60)) ORDER BY scanned_at LIMIT 1",
    )
    .fetch_all(db)
    .await
}

/// PDF sạch của 30 ngày gần nhất, quét lần cuối trên 20 giờ trước.
async fn next_rescan(db: &PgPool) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM attachments WHERE kind = 'pdf' AND scan = 'clean' AND created_at > now() - interval '30 days'
           AND scanned_at < now() - interval '20 hours' ORDER BY scanned_at LIMIT $1",
    )
    .bind(BATCH)
    .fetch_all(db)
    .await
}

/// Một đợt. None = không có việc (hoặc freshclam đang giữ khóa) ⇒ người gọi nghỉ rồi thử lại.
pub async fn run_once(
    db: &PgPool,
    dir: &Path,
    clam: &ClamScan,
    rescan: bool,
) -> Result<Option<Report>, sqlx::Error> {
    let mut ids = next(db).await?;
    if ids.is_empty() && rescan {
        ids = next_rescan(db).await?;
    }
    if ids.is_empty() {
        return Ok(None);
    }
    let paths: Vec<PathBuf> = ids
        .iter()
        .map(|id| services::attachments::path(dir, *id))
        .collect();
    let found = match clam.scan(&paths).await {
        Ok(Some(f)) => f,
        Ok(None) => return Ok(None),
        Err(e) => {
            tracing::error!(error = %e, files = ids.len(), "không chạy được clamscan; tệp vẫn bị khóa");
            HashMap::new()
        }
    };
    let mut r = Report::default();
    for (id, path) in ids.iter().zip(&paths) {
        match found.get(path) {
            Some(Verdict::Clean) => {
                sqlx::query("UPDATE attachments SET scan = 'clean', scan_detail = NULL, scanned_at = now() WHERE id = $1 AND scan IN ('pending','clean')")
                    .bind(id)
                    .execute(db)
                    .await?;
                r.clean += 1;
            }
            Some(Verdict::Blocked(state, name)) => {
                let mut tx = db.begin().await?;
                let n = sqlx::query("UPDATE attachments SET scan = $2, scan_detail = $3, scanned_at = now() WHERE id = $1 AND scan IN ('pending','clean')")
                    .bind(id)
                    .bind(state)
                    .bind(name)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                if n > 0 {
                    outbox::enqueue(
                        &mut tx,
                        "attachment.blocked",
                        &json!({ "attachment_id": id }),
                    )
                    .await?;
                }
                tx.commit().await?;
                tracing::warn!(%id, state, name, "đã chặn tệp đính kèm");
                r.blocked += 1;
            }
            None => {
                let n: Option<i32> = sqlx::query_scalar(
                    "UPDATE attachments SET scan_attempts = scan_attempts + 1, scanned_at = now() WHERE id = $1 AND scan IN ('pending','clean') RETURNING scan_attempts",
                )
                .bind(id)
                .fetch_optional(db)
                .await?;
                // Không còn hàng: tệp vừa được dọn trong lúc quét, không phải lỗi.
                if let Some(attempts) = n {
                    tracing::error!(%id, attempts, "chưa quét được tệp đính kèm");
                    r.failed += 1;
                }
            }
        }
    }
    Ok(Some(r))
}

/// Cảnh báo khi bộ mẫu thiếu hoặc cũ. Vẫn quét tiếp: mẫu cũ tốt hơn không quét.
pub fn check_db_age(clam: &ClamScan) -> bool {
    match clam.db_age_days() {
        Some(d) if d < STALE_DAYS => true,
        age => {
            tracing::error!(age_days = age, db = %clam.db.display(), "bộ mẫu virus thiếu hoặc quá cũ; kiểm tra freshclam");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_ok_is_clean() {
        let f: Vec<PathBuf> = ["/u/1", "/u/2", "/u/3", "/u/4", "/u/5", "/u/6"]
            .map(PathBuf::from)
            .into();
        let r = parse(
            "LibClamAV Warning: x\n/u/1: OK\n/u/2: Win.Test.EICAR_HDB-1 FOUND\n/u/2: OK\n/u/3: Heuristics.Encrypted.PDF FOUND\n\
             /u/3: Pdf.Exploit.X FOUND\n/u/4: Heuristics.Limits.Exceeded.MaxFileSize FOUND\n/u/5: Can't open file ERROR\n/la: OK\n/u/6: OK FOUND",
            &f,
        );
        assert_eq!(r.get(&f[0]), Some(&Verdict::Clean));
        assert!(matches!(
            r.get(&f[1]),
            Some(Verdict::Blocked("infected", _))
        ));
        assert!(
            matches!(r.get(&f[2]), Some(Verdict::Blocked("infected", n)) if n == "Pdf.Exploit.X")
        );
        assert!(matches!(
            r.get(&f[3]),
            Some(Verdict::Blocked("unscannable", _))
        ));
        assert_eq!(r.get(&f[4]), None);
        assert!(matches!(
            r.get(&f[5]),
            Some(Verdict::Blocked("infected", _))
        ));
        assert_eq!(r.len(), 5, "không nhận tệp ngoài danh sách");
    }
}
