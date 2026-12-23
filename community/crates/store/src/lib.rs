//! Truy cập DB. Mọi truy cập của request người dùng phải đi qua `Db::begin_as`.
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("unsafe database role: {0}")]
    UnsafeRole(String),
}

#[derive(Clone)]
pub struct Db {
    pool: PgPool,
    /// Pool riêng (role `community_search`, SELECT-only, BYPASSRLS) cho tìm kiếm; None ⇒ dùng pool chính (chậm hơn nhưng vẫn đúng).
    search_pool: Option<PgPool>,
}

impl Db {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            search_pool: None,
        }
    }

    pub fn with_search_pool(mut self, pool: PgPool) -> Self {
        self.search_pool = Some(pool);
        self
    }

    /// Pool dành cho truy vấn tìm kiếm. Người gọi PHẢI tự lọc quyền tường minh (pool này không bị RLS giới hạn).
    pub fn search_pool(&self) -> &PgPool {
        self.search_pool.as_ref().unwrap_or(&self.pool)
    }

    pub fn has_search_pool(&self) -> bool {
        self.search_pool.is_some()
    }

    /// Từ chối khởi động nếu role hiện tại là superuser hoặc BYPASSRLS (sẽ bỏ qua RLS).
    /// `allow_bypass` chỉ dành cho pool của worker.
    pub async fn assert_role_safe(&self, allow_bypass: bool) -> Result<(), StoreError> {
        let (name, sup, bypass): (String, bool, bool) = sqlx::query_as(
            "SELECT r.rolname::text, r.rolsuper, r.rolbypassrls FROM pg_roles r WHERE r.rolname = current_user",
        )
        .fetch_one(&self.pool)
        .await?;
        if sup || (bypass && !allow_bypass) {
            return Err(StoreError::UnsafeRole(format!(
                "{name}: superuser={sup} bypassrls={bypass}"
            )));
        }
        Ok(())
    }

    /// Pool tìm kiếm phải KHÔNG phải superuser và KHÔNG có quyền ghi vào bảng nội dung.
    pub async fn assert_search_role_safe(&self) -> Result<(), StoreError> {
        let Some(pool) = &self.search_pool else {
            return Ok(());
        };
        let (name, sup, can_write): (String, bool, bool) = sqlx::query_as(
            "SELECT r.rolname::text, r.rolsuper,
                    (has_table_privilege(r.rolname, 'questions', 'INSERT,UPDATE,DELETE')
                     OR has_table_privilege(r.rolname, 'sessions', 'SELECT')
                     OR has_table_privilege(r.rolname, 'outbox', 'SELECT'))
             FROM pg_roles r WHERE r.rolname = current_user",
        )
        .fetch_one(pool)
        .await?;
        if sup || can_write {
            return Err(StoreError::UnsafeRole(format!(
                "search role {name}: superuser={sup} excess_privileges={can_write}"
            )));
        }
        Ok(())
    }

    /// Mở transaction với `app.user_id` (SET LOCAL ⇒ tự reset khi kết thúc transaction).
    pub async fn begin_as(
        &self,
        user_id: Uuid,
    ) -> Result<Transaction<'static, Postgres>, StoreError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT set_config('app.user_id', $1, true)")
            .bind(user_id.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    /// Transaction KHÔNG có người dùng: RLS trả 0 dòng (fail closed).
    pub async fn begin_anonymous(&self) -> Result<Transaction<'static, Postgres>, StoreError> {
        Ok(self.pool.begin().await?)
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

pub mod actor;
pub mod migrate;
pub mod outbox;
pub mod rate_limit;
pub mod retention;
