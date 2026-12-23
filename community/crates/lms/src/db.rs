//! Đọc người dùng, ghi danh và mã đăng nhập từ các view `community_export` trong database LMS (deploy/lms/community_export.sql).
//!
//! Chỉ đọc. Nghi ngờ thì trả `Unavailable`: `NotFound` làm tài khoản bị khóa, còn danh sách ghi danh rỗng làm người dùng mất
//! quyền ghi, nên một view hỏng hoặc bị RLS lọc hết không được trông giống "không có dữ liệu".
use std::time::Duration;

use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions, PgSslMode},
};
use uuid::Uuid;

use crate::{
    BoxFut, Enrollment, LmsClient, LmsError, LmsIdentity, Organization, code_hash, pkce_challenge,
};

const ROLES: [&str; 5] = [
    "super_admin",
    "lms_admin",
    "instructor",
    "learner",
    "org_manager",
];

/// Role có quyền nhiều hơn mức cần: superuser, bỏ qua RLS, ghi được bảng nào đó, hoặc đọc được bảng gốc của LMS.
const TOO_POWERFUL: &str = "
SELECT (SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = current_user)
    OR EXISTS (
      SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
      WHERE c.relkind IN ('r','p','v','m','f') AND n.nspname !~ '^(pg_|information_schema)' AND has_schema_privilege(n.oid, 'USAGE')
        AND (has_table_privilege(c.oid, 'INSERT,UPDATE,DELETE,TRUNCATE') OR has_any_column_privilege(c.oid, 'INSERT,UPDATE')
             OR (n.nspname IN ('public','auth') AND has_any_column_privilege(c.oid, 'SELECT'))))";

pub struct DbLms {
    pool: PgPool,
}

impl DbLms {
    /// Không kết nối ngay: LMS đang ngừng thì Community vẫn phải khởi động được.
    pub fn new(url: &str) -> Result<Self, String> {
        let opt: PgConnectOptions = url
            .parse()
            .map_err(|e| format!("LMS_DATABASE_URL không hợp lệ: {e}"))?;
        let local = opt.get_socket().is_some()
            || matches!(opt.get_host(), "127.0.0.1" | "localhost" | "::1" | "[::1]");
        if !local && !matches!(opt.get_ssl_mode(), PgSslMode::VerifyFull) {
            return Err("LMS_DATABASE_URL tới máy khác phải có sslmode=verify-full".into());
        }
        let pool = PgPoolOptions::new()
            // Ít kết nối: database này là của LMS, Community không được chiếm chỗ của nó.
            .max_connections(2)
            .acquire_timeout(Duration::from_secs(3))
            .idle_timeout(Duration::from_secs(60))
            .after_connect(|c, _| {
                Box::pin(async move {
                    if sqlx::query_scalar(TOO_POWERFUL).fetch_one(c).await? {
                        tracing::error!(
                            "role đọc LMS có quá nhiều quyền; xem deploy/lms/community_export.sql"
                        );
                        return Err(sqlx::Error::Configuration(
                            "role đọc LMS có quá nhiều quyền".into(),
                        ));
                    }
                    Ok(())
                })
            })
            .connect_lazy_with(opt.options([
                ("default_transaction_read_only", "on"),
                ("statement_timeout", "3000"),
            ]));
        Ok(Self { pool })
    }

    async fn exchange_code(&self, code: &str, verifier: &str) -> Result<LmsIdentity, LmsError> {
        // Trần 5 phút: LMS cấu hình nhầm hạn dài thì mã bị từ chối, không sống hàng ngày.
        let row: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT lms_user_id, challenge FROM community_export.sso_codes
             WHERE code_hash = $1 AND expires_at > now() AND expires_at <= now() + interval '5 minutes'",
        )
        .bind(code_hash(code))
        .fetch_optional(&self.pool)
        .await
        .map_err(failed)?;
        let (user, challenge) = row.ok_or(LmsError::InvalidCode)?;
        if pkce_challenge(verifier) != challenge {
            return Err(LmsError::InvalidCode);
        }
        self.identity(user).await
    }

    async fn identity(&self, id: Uuid) -> Result<LmsIdentity, LmsError> {
        type Row = (String, String, bool, Option<String>, Option<String>);
        let mut rows: Vec<Row> = sqlx::query_as(
            "SELECT coalesce(nullif(left(btrim(display_name), 120), ''), 'Người dùng'), role, is_active, org_id, org_name
             FROM community_export.users WHERE lms_user_id = $1 LIMIT 2",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        if rows.len() > 1 {
            return Err(bad(id, "trùng dòng trong view users"));
        }
        let Some((display_name, role, is_active, org_id, org_name)) = rows.pop() else {
            self.not_empty("SELECT EXISTS (SELECT 1 FROM community_export.users)")
                .await?;
            return Err(LmsError::NotFound);
        };
        if !ROLES.contains(&role.as_str()) {
            return Err(bad(id, "vai trò lạ"));
        }
        // Trùng khóa học (ghi danh lại): còn hiệu lực và vai trò giảng viên được ưu tiên.
        let enrollments: Vec<(String, String, String, bool)> = sqlx::query_as(
            "SELECT DISTINCT ON (course_id) course_id, coalesce(nullif(left(btrim(course_name), 300), ''), course_id), role, active
             FROM community_export.enrollments WHERE lms_user_id = $1
             ORDER BY course_id, active DESC, role = 'instructor' DESC",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        if enrollments.is_empty() {
            self.not_empty("SELECT EXISTS (SELECT 1 FROM community_export.enrollments)")
                .await?;
        }
        if enrollments.iter().any(|(c, _, r, _)| {
            c.trim().is_empty() || !matches!(r.as_str(), "learner" | "instructor")
        }) {
            return Err(bad(id, "ghi danh sai"));
        }
        Ok(LmsIdentity {
            lms_user_id: id,
            display_name,
            role,
            is_active,
            organization: org_id
                .filter(|o| !o.trim().is_empty())
                .map(|org_id| Organization {
                    name: org_name
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| org_id.clone()),
                    org_id,
                }),
            enrollments: enrollments
                .into_iter()
                .map(|(course_id, course_name, role, active)| Enrollment {
                    course_id,
                    course_name,
                    role,
                    active,
                })
                .collect(),
        })
    }

    async fn not_empty(&self, sql: &str) -> Result<(), LmsError> {
        if sqlx::query_scalar(sql)
            .fetch_one(&self.pool)
            .await
            .map_err(failed)?
        {
            return Ok(());
        }
        tracing::error!(sql, "view của LMS không có dòng nào; coi là LMS lỗi");
        Err(LmsError::Unavailable)
    }
}

fn failed(e: sqlx::Error) -> LmsError {
    tracing::warn!(error = %e, "không đọc được database LMS");
    match e {
        // NULL ở cột bắt buộc, sai kiểu.
        sqlx::Error::ColumnDecode { .. } => LmsError::BadData,
        _ => LmsError::Unavailable,
    }
}

fn bad(id: Uuid, why: &str) -> LmsError {
    tracing::warn!(%id, why, "dữ liệu LMS của một người dùng bị sai");
    LmsError::BadData
}

impl LmsClient for DbLms {
    fn exchange<'a>(
        &'a self,
        code: &'a str,
        verifier: &'a str,
    ) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
        Box::pin(self.exchange_code(code, verifier))
    }

    fn introspect<'a>(&'a self, lms_user_id: Uuid) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
        Box::pin(self.identity(lms_user_id))
    }
}
