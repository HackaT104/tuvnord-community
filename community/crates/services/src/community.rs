//! Community & membership: đồng bộ từ LMS, danh sách community của tôi.
//! Quy tắc (PHASE3_PLAN D2/D3): ghi danh còn hiệu lực ⇒ full; hết hạn/hủy ⇒ readonly (giữ đọc, mất ghi);
//! giảng viên của khóa ⇒ moderator trong community khóa đó; membership `manual` (expert/admin gán tay) không bị đồng bộ ghi đè.
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Postgres, Transaction};
use store::Db;
use uuid::Uuid;

use crate::{
    lms::{LmsClient, LmsError, LmsIdentity},
    qa::ServiceError,
};

fn slug_for(prefix: &str, lms_ref: &str) -> String {
    let norm: String = lms_ref
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(40)
        .collect();
    let h = hex6(lms_ref);
    format!("{prefix}-{norm}-{h}")
}

fn hex6(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .take(3)
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn ensure_community(
    tx: &mut Transaction<'_, Postgres>,
    kind: &str,
    lms_ref: &str,
    name: &str,
) -> Result<Uuid, sqlx::Error> {
    let prefix = if kind == "course" { "course" } else { "org" };
    sqlx::query_scalar(
        "INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (kind, lms_ref) DO UPDATE SET name = EXCLUDED.name RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(kind)
    .bind(lms_ref)
    .bind(slug_for(prefix, lms_ref))
    .bind(name)
    .fetch_one(&mut **tx)
    .await
}

async fn upsert_membership(
    tx: &mut Transaction<'_, Postgres>,
    community: Uuid,
    user: Uuid,
    role: &str,
    source: &str,
    access: &str,
) -> Result<(), sqlx::Error> {
    // WHERE: không ghi đè dòng do người quản trị gán tay, hay quyền của quản trị viên LMS (trigger ở migration 0018).
    sqlx::query(
        "INSERT INTO memberships(community_id,user_id,role,source,access) VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (community_id,user_id) DO UPDATE SET role = EXCLUDED.role, access = EXCLUDED.access, source = EXCLUDED.source
         WHERE memberships.source NOT IN ('manual', 'lms_admin')",
    )
    .bind(community)
    .bind(user)
    .bind(role)
    .bind(source)
    .bind(access)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub user_id: Uuid,
    pub communities: usize,
    pub downgraded: u64,
}

/// Upsert người dùng + đồng bộ membership theo danh tính LMS, trong MỘT transaction.
pub async fn sync_user(db: &Db, id: &LmsIdentity) -> Result<SyncReport, ServiceError> {
    let mut tx = db.begin_anonymous().await?;
    let status = if id.is_active {
        "active"
    } else {
        "lms_disabled"
    };
    let uid: Uuid = sqlx::query_scalar(
        "INSERT INTO users(id,lms_user_id,display_name,role_cache,status,org_id) VALUES ($1,$2,$3,$4,$5,NULL)
         ON CONFLICT (lms_user_id) DO UPDATE SET display_name=EXCLUDED.display_name, role_cache=EXCLUDED.role_cache,
           status=EXCLUDED.status, last_sync_at=now() RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(id.lms_user_id)
    .bind(&id.display_name)
    .bind(&id.role)
    .bind(status)
    .fetch_one(&mut *tx)
    .await?;
    if !id.is_active {
        // Tài khoản bị khóa ở LMS: thu hồi mọi phiên ngay.
        sqlx::query(
            "UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(uid)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(SyncReport {
            user_id: uid,
            ..Default::default()
        });
    }
    let mut keep: Vec<Uuid> = vec![];
    // Community toàn cục: mọi người dùng đang hoạt động là member.
    sqlx::query("INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES ($1,'global',NULL,'global','Cộng đồng chung') ON CONFLICT (slug) DO NOTHING")
        .bind(Uuid::now_v7())
        .execute(&mut *tx)
        .await?;
    let global: Uuid = sqlx::query_scalar("SELECT id FROM communities WHERE slug = 'global'")
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO memberships(community_id,user_id,role,source,access) VALUES ($1,$2,'member','manual','full') ON CONFLICT DO NOTHING")
        .bind(global)
        .bind(uid)
        .execute(&mut *tx)
        .await?;
    for e in &id.enrollments {
        let c = ensure_community(&mut tx, "course", &e.course_id, &e.course_name).await?;
        let role = if e.active && e.role == "instructor" {
            "moderator"
        } else {
            "member"
        };
        upsert_membership(
            &mut tx,
            c,
            uid,
            role,
            "lms_enrollment",
            if e.active { "full" } else { "readonly" },
        )
        .await?;
        keep.push(c);
    }
    if let Some(o) = &id.organization {
        let c = ensure_community(&mut tx, "organization", &o.org_id, &o.name).await?;
        let role = if id.role == "org_manager" {
            "moderator"
        } else {
            "member"
        };
        upsert_membership(&mut tx, c, uid, role, "organization", "full").await?;
        keep.push(c);
    }
    // Không còn trong dữ liệu LMS ⇒ chỉ đọc, bỏ quyền điều hành (D3).
    let downgraded = sqlx::query(
        "UPDATE memberships SET access='readonly', role='member'
         WHERE user_id=$1 AND source IN ('lms_enrollment','organization') AND community_id <> ALL($2)
           AND (access <> 'readonly' OR role <> 'member')",
    )
    .bind(uid)
    .bind(&keep)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(SyncReport {
        user_id: uid,
        communities: keep.len(),
        downgraded,
    })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SyncStats {
    pub synced: usize,
    pub failed: usize,
    /// Đã khóa vì LMS không còn tài khoản.
    pub deleted: usize,
    /// Đã khóa vì tài khoản bị khóa ở LMS.
    pub disabled: usize,
    /// Đáng lẽ bị khóa nhưng số lượng bất thường ⇒ giữ nguyên, chờ người vận hành.
    pub held: usize,
    /// false nếu tiến trình khác đang đồng bộ (không giữ được khóa).
    pub leader: bool,
}

pub const SYNC_LOCK_KEY: i64 = 0x434F_4D4D_5359;

/// Chừng này người thì luôn được khóa bình thường: cộng đồng nhỏ, một người nghỉ đã vượt 10%.
const LOCK_FLOOR: i64 = 5;

/// Chừng này lỗi liên tiếp thì coi là LMS ngừng hoạt động.
const LMS_DOWN_AFTER: usize = 5;

/// Số người sắp khóa có vượt `percent`% của `total` không.
fn too_many(locking: i64, total: i64, percent: i64) -> bool {
    locking > LOCK_FLOOR && locking * 100 > total * percent
}

#[derive(Debug, Clone, Copy)]
pub struct SyncPolicy {
    pub stale_secs: i32,
    pub batch: i64,
    /// Ngưỡng tự dừng: LMS trả "không tìm thấy" hoặc "bị khóa" cho quá chừng này % số người (của một lượt, hoặc của toàn bộ
    /// tài khoản trong 24 giờ) thì coi là LMS trả sai và không khóa ai. 100 = tắt.
    pub max_lock_percent: i64,
}

impl Default for SyncPolicy {
    fn default() -> Self {
        Self {
            stale_secs: 900,
            batch: 200,
            max_lock_percent: 10,
        }
    }
}

/// Đồng bộ định kỳ những người dùng quá hạn `stale_secs`. Chỉ một tiến trình chạy tại một thời điểm.
pub async fn sync_stale(
    db: &Db,
    lms: &dyn LmsClient,
    policy: SyncPolicy,
) -> Result<SyncStats, ServiceError> {
    let mut conn = db.pool().acquire().await?;
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(SYNC_LOCK_KEY)
        .fetch_one(&mut *conn)
        .await?;
    if !got {
        return Ok(SyncStats::default());
    }
    let result = sync_batch(db, &mut conn, lms, policy).await;
    // Luôn nhả khóa, kể cả khi lỗi.
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(SYNC_LOCK_KEY)
        .execute(&mut *conn)
        .await?;
    result
}

async fn sync_batch(
    db: &Db,
    conn: &mut PgConnection,
    lms: &dyn LmsClient,
    policy: SyncPolicy,
) -> Result<SyncStats, ServiceError> {
    let mut stats = SyncStats {
        leader: true,
        ..Default::default()
    };
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE users SET last_sync_attempt_at = now() WHERE id IN (
           SELECT id FROM users WHERE status = 'active' AND last_sync_at < now() - make_interval(secs => $1)
           ORDER BY greatest(last_sync_at, last_sync_attempt_at) LIMIT $2) RETURNING lms_user_id",
    )
    .bind(f64::from(policy.stale_secs))
    .bind(policy.batch)
    .fetch_all(&mut *conn)
    .await?;
    // Việc khóa để tới cuối lượt: phải biết cả lượt có bao nhiêu người mới phân biệt được "vài người nghỉ" với "LMS trả sai".
    let (mut missing, mut disabled) = (vec![], vec![]);
    let mut streak = 0;
    for lms_id in ids {
        let answer = lms.introspect(lms_id).await;
        streak = match &answer {
            Err(LmsError::NotFound | LmsError::BadData) | Ok(_) => 0,
            Err(_) => streak + 1,
        };
        match answer {
            Err(e) if streak >= LMS_DOWN_AFTER => {
                stats.failed += 1;
                stats.held = missing.len() + disabled.len();
                // Mỗi lần chờ có thể mất nhiều giây; hỏi hết 200 người là giữ khóa và kết nối DB hàng chục phút. Những câu trả lời
                // "không tìm thấy" nhận được ngay trước khi LMS hỏng cũng không đáng tin.
                tracing::error!(error = ?e, streak, "LMS không trả lời; dừng lượt đồng bộ, không khóa ai");
                return Ok(stats);
            }
            other => match other {
                Ok(identity) if !identity.is_active => disabled.push(lms_id),
                Ok(identity) => match sync_user(db, &identity).await {
                    Ok(_) => stats.synced += 1,
                    // Một người lỗi dữ liệu không được chặn những người sau.
                    Err(e) => {
                        tracing::warn!(error = %e, "không ghi được kết quả đồng bộ LMS của một người dùng");
                        stats.failed += 1;
                    }
                },
                Err(LmsError::NotFound) => missing.push(lms_id),
                Err(e) => {
                    tracing_warn(&e);
                    stats.failed += 1;
                }
            },
        }
    }
    let locking = (missing.len() + disabled.len()) as i64;
    if locking == 0 {
        return Ok(stats);
    }
    // Khóa xong thì last_sync_at = lúc khóa, nên đếm được số người đã khóa trong 24 giờ.
    let (accounts, locked_today): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'active' OR recent), count(*) FILTER (WHERE status <> 'active' AND recent)
         FROM (SELECT status, last_sync_at > now() - interval '24 hours' AS recent FROM users) u",
    )
    .fetch_one(&mut *conn)
    .await?;
    let checked = locking + stats.synced as i64;
    if too_many(locking, checked, policy.max_lock_percent)
        || too_many(locked_today + locking, accounts, policy.max_lock_percent)
    {
        stats.held = locking as usize;
        tracing::error!(
            missing = missing.len(),
            disabled = disabled.len(),
            checked,
            locked_today,
            accounts,
            "TẠM DỪNG khóa tài khoản: LMS báo quá nhiều người không còn quyền. Không ai bị khóa trong lượt này. \
             Kiểm tra LMS; nếu số liệu đúng, tăng LMS_SYNC_MAX_LOCK_PERCENT rồi khởi động lại"
        );
        return Ok(stats);
    }
    stats.deleted = lock_accounts(conn, &missing, "deleted", policy.stale_secs).await?;
    stats.disabled = lock_accounts(conn, &disabled, "lms_disabled", policy.stale_secs).await?;
    Ok(stats)
}

/// Khóa và thu hồi phiên (ẩn danh hóa nội dung = D4, làm sau, cần xác nhận pháp lý).
/// Bỏ qua người vừa đăng nhập lại trong lúc lượt đang chạy: LMS mới xác nhận họ, câu trả lời đang giữ đã cũ.
async fn lock_accounts(
    conn: &mut PgConnection,
    lms_ids: &[Uuid],
    status: &str,
    stale_secs: i32,
) -> Result<usize, ServiceError> {
    let n: i64 = sqlx::query_scalar(
        "WITH locked AS (
           UPDATE users SET status = $2, last_sync_at = now()
           WHERE lms_user_id = ANY($1) AND status = 'active' AND last_sync_at < now() - make_interval(secs => $3) RETURNING id),
         revoked AS (UPDATE sessions SET revoked_at = now() WHERE revoked_at IS NULL AND user_id IN (SELECT id FROM locked))
         SELECT count(*) FROM locked",
    )
    .bind(lms_ids)
    .bind(status)
    .bind(f64::from(stale_secs))
    .fetch_one(conn)
    .await?;
    Ok(n as usize)
}

fn tracing_warn(e: &LmsError) {
    tracing::warn!(error = ?e, "lms introspect failed");
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct MyCommunity {
    pub id: Uuid,
    pub kind: String,
    pub slug: String,
    pub name: String,
    /// member | expert | moderator | admin
    pub role: String,
    /// full | readonly
    pub access: String,
    /// Số người đang vào được cộng đồng này (còn hạn, tài khoản không bị khóa), gồm cả người chỉ đọc.
    pub member_count: i64,
    /// Ảnh bìa khóa học lấy từ LMS; `null` = giao diện dùng ảnh minh họa. Ảnh đổi thì địa chỉ đổi.
    pub cover_url: Option<String>,
}

/// Điều kiện "cộng đồng của tôi" ($1 = người xem; bí danh m = memberships, c = communities). Dùng chung để không nơi nào
/// quên trường hợp đình chỉ hay cộng đồng đã đóng: RLS chỉ kiểm tra membership, không kiểm tra hai điều này.
macro_rules! my_communities_from {
    () => {
        "FROM memberships m JOIN communities c ON c.id = m.community_id
    WHERE m.user_id = $1 AND (m.valid_to IS NULL OR m.valid_to > now()) AND c.status = 'active'
      AND NOT EXISTS (SELECT 1 FROM user_sanctions s WHERE s.user_id = $1 AND s.kind = 'suspend' AND s.revoked_at IS NULL
                      AND (s.expires_at IS NULL OR s.expires_at > now()) AND (s.community_id IS NULL OR s.community_id = c.id))"
    };
}
pub(crate) use my_communities_from;

// Quản trị viên LMS có mặt ở mọi cộng đồng để quản trị, không tính là người học của khóa.
const MY_COMMUNITIES_SQL: &str = concat!(
    "SELECT c.id, c.kind, c.slug, c.name, m.role, m.access,
       (SELECT count(*) FROM memberships o JOIN users u ON u.id = o.user_id AND u.status = 'active'
        WHERE o.community_id = c.id AND (o.valid_to IS NULL OR o.valid_to > now())
          AND (o.source <> 'lms_admin' OR c.kind = 'global')) AS member_count,
       (SELECT '/api/covers/' || v.hash FROM course_covers v WHERE c.kind = 'course' AND v.lms_ref = c.lms_ref) AS cover_url ",
    my_communities_from!()
);

pub async fn list_mine(db: &Db, user_id: Uuid) -> Result<Vec<MyCommunity>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let rows = sqlx::query_as(&format!(
        "{MY_COMMUNITIES_SQL} ORDER BY (c.kind = 'global') DESC, c.name"
    ))
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows)
}

/// 404 nếu không phải thành viên (gộp "không tồn tại" và "không có quyền").
pub async fn get_mine(db: &Db, user_id: Uuid, id: Uuid) -> Result<MyCommunity, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let row = sqlx::query_as(&format!("{MY_COMMUNITIES_SQL} AND c.id = $2"))
        .bind(user_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.rollback().await?;
    row.ok_or(ServiceError::NotFound)
}
