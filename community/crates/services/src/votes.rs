//! Vote, đáp án được chấp nhận, quản lý tag.
use domain::policy::{Action, ContentStatus, Target, can, can_accept, can_vote};
use serde::Serialize;
use std::collections::HashMap;
use store::{Db, outbox};
use uuid::Uuid;

use crate::{
    common::*,
    qa::{ServiceError, TagView},
};

#[derive(Debug, Clone, Copy, Serialize, utoipa::ToSchema)]
pub struct VoteResult {
    /// Tổng điểm sau thao tác (= tổng `value` của mọi vote).
    pub score: i32,
    /// Vote hiện tại của bạn: 1, -1 hoặc 0 (đã hủy).
    pub my_vote: i16,
}

#[derive(Debug, Clone, Copy)]
pub enum VoteTarget {
    Question(Uuid),
    Answer(Uuid),
}

/// Đặt vote của người dùng: `value` ∈ {1, -1, 0}; 0 = hủy. Idempotent theo giá trị đích.
pub async fn set_vote(
    db: &Db,
    user_id: Uuid,
    target: VoteTarget,
    value: i16,
) -> Result<VoteResult, ServiceError> {
    if !(-1..=1).contains(&value) {
        return Err(ServiceError::Invalid("Giá trị vote phải là 1, -1 hoặc 0"));
    }
    let mut tx = db.begin_as(user_id).await?;
    let (table, vtable, col, id) = match target {
        VoteTarget::Question(i) => ("questions", "question_votes", "question_id", i),
        VoteTarget::Answer(i) => ("answers", "answer_votes", "answer_id", i),
    };
    let row: Option<(Uuid, String, Uuid)> = sqlx::query_as(&format!(
        "SELECT community_id, status, author_id FROM {table} WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (community_id, status, author) = row.ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    let t = Target {
        status: status_of(&status),
        is_author: author == user_id,
    };
    if !can(&actor, Action::Read, &t) {
        return Err(ServiceError::NotFound);
    }
    // Bài đã xóa/ẩn/đóng không nhận vote; tự vote bị cấm; downvote cần vai trò.
    if t.status != ContentStatus::Open
        && !(matches!(target, VoteTarget::Answer(_)) && status == "visible")
    {
        return Err(ServiceError::Forbidden);
    }
    if value != 0 && !can_vote(&actor, value, t.is_author) {
        return Err(ServiceError::Forbidden);
    }
    if value == 0 && t.is_author {
        return Err(ServiceError::Forbidden);
    }
    // Quyền đã qua ⇒ mới khóa dòng đích (RLS ghi chỉ cho phép thành viên full; người chỉ đọc đã bị chặn ở trên với 403 rõ ràng).
    let locked: Option<String> = sqlx::query_scalar(&format!(
        "SELECT status FROM {table} WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if locked.as_deref() != Some(status.as_str()) {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    if value == 0 {
        sqlx::query(&format!(
            "DELETE FROM {vtable} WHERE user_id = $1 AND {col} = $2"
        ))
        .bind(user_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(&format!("INSERT INTO {vtable}(user_id, {col}, value) VALUES ($1,$2,$3) ON CONFLICT (user_id, {col}) DO UPDATE SET value = EXCLUDED.value, created_at = now()"))
            .bind(user_id)
            .bind(id)
            .bind(value)
            .execute(&mut *tx)
            .await?;
    }
    let score: i32 = sqlx::query_scalar(&format!("UPDATE {table} SET score = (SELECT COALESCE(SUM(value), 0) FROM {vtable} WHERE {col} = $1) WHERE id = $1 RETURNING score")).bind(id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(VoteResult {
        score,
        my_vote: value,
    })
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct MyVotes {
    pub question: i16,
    /// answer_id → 1 | -1 (chỉ các câu trả lời bạn đã vote).
    pub answers: HashMap<Uuid, i16>,
}

pub async fn my_votes(db: &Db, user_id: Uuid, question_id: Uuid) -> Result<MyVotes, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let row: Option<(Uuid, String, Uuid)> =
        sqlx::query_as("SELECT community_id, status, author_id FROM questions WHERE id = $1")
            .bind(question_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (community_id, status, author) = row.ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    if !can(
        &actor,
        Action::Read,
        &Target {
            status: status_of(&status),
            is_author: author == user_id,
        },
    ) {
        return Err(ServiceError::NotFound);
    }
    let q: Option<i16> =
        sqlx::query_scalar("SELECT value FROM question_votes WHERE user_id=$1 AND question_id=$2")
            .bind(user_id)
            .bind(question_id)
            .fetch_optional(&mut *tx)
            .await?;
    let a: Vec<(Uuid, i16)> = sqlx::query_as("SELECT v.answer_id, v.value FROM answer_votes v JOIN answers a ON a.id = v.answer_id WHERE v.user_id=$1 AND a.question_id=$2").bind(user_id).bind(question_id).fetch_all(&mut *tx).await?;
    tx.rollback().await?;
    Ok(MyVotes {
        question: q.unwrap_or(0),
        answers: a.into_iter().collect(),
    })
}

/// Chấp nhận (Some) hoặc bỏ chấp nhận (None) đáp án. Quyền kiểm tra ở đây, không chỉ ở handler.
pub async fn set_accepted(
    db: &Db,
    user_id: Uuid,
    question_id: Uuid,
    answer_id: Option<Uuid>,
) -> Result<Option<Uuid>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let row: Option<(Uuid, String, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT community_id, status, author_id, accepted_answer_id FROM questions WHERE id = $1",
    )
    .bind(question_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (community_id, status, author, _) = row.ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    let t = Target {
        status: status_of(&status),
        is_author: author == user_id,
    };
    if !can(&actor, Action::Read, &t) {
        return Err(ServiceError::NotFound);
    }
    if !can_accept(&actor, t.is_author) {
        return Err(ServiceError::Forbidden);
    }
    if !matches!(t.status, ContentStatus::Open | ContentStatus::Closed) {
        return Err(ServiceError::Forbidden);
    }
    // Khóa câu hỏi rồi đọc lại đáp án hiện tại: hai lần chấp nhận đồng thời được tuần tự hóa.
    let locked: Option<(String, Option<Uuid>)> =
        sqlx::query_as("SELECT status, accepted_answer_id FROM questions WHERE id = $1 FOR UPDATE")
            .bind(question_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (lstatus, current) = locked.ok_or(ServiceError::NotFound)?;
    if lstatus != status {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    if let Some(aid) = answer_id {
        // Phải là câu trả lời còn hiển thị của ĐÚNG câu hỏi này (FK composite là lớp bảo vệ thứ hai).
        let ok: Option<Uuid> = sqlx::query_scalar("SELECT author_id FROM answers WHERE id = $1 AND question_id = $2 AND status = 'visible'").bind(aid).bind(question_id).fetch_optional(&mut *tx).await?;
        let answer_author = ok.ok_or(ServiceError::NotFound)?;
        if current != Some(aid) {
            sqlx::query(
                "UPDATE questions SET accepted_answer_id = $2, updated_at = now() WHERE id = $1",
            )
            .bind(question_id)
            .bind(aid)
            .execute(&mut *tx)
            .await?;
            outbox::enqueue(&mut tx, "answer.accepted", &serde_json::json!({ "question_id": question_id, "answer_id": aid, "answer_author_id": answer_author, "community_id": community_id, "actor_id": user_id })).await?;
        }
    } else if current.is_some() {
        sqlx::query(
            "UPDATE questions SET accepted_answer_id = NULL, updated_at = now() WHERE id = $1",
        )
        .bind(question_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(answer_id)
}

// ---------- Tag ----------

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct TagItem {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
}

impl From<TagItem> for TagView {
    fn from(t: TagItem) -> Self {
        TagView {
            slug: t.slug,
            name: t.name,
        }
    }
}

pub async fn list_tags(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Vec<TagItem>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    if !can(
        &actor,
        Action::Read,
        &Target {
            status: ContentStatus::Open,
            is_author: false,
        },
    ) {
        return Err(ServiceError::NotFound);
    }
    let rows =
        sqlx::query_as("SELECT id, slug, name FROM tags WHERE community_id = $1 ORDER BY slug")
            .bind(community_id)
            .fetch_all(&mut *tx)
            .await?;
    tx.rollback().await?;
    Ok(rows)
}

pub fn valid_slug(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=35).contains(&b.len())
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !s.chars().any(|c| c.is_ascii_uppercase())
}

pub async fn create_tag(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    slug: &str,
    name: &str,
) -> Result<TagItem, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    let t = Target {
        status: ContentStatus::Open,
        is_author: false,
    };
    if !can(&actor, Action::Read, &t) {
        return Err(ServiceError::NotFound);
    }
    if !can(&actor, Action::Administer, &t) {
        return Err(ServiceError::Forbidden);
    }
    let (slug, name) = (slug.trim(), name.trim());
    if !valid_slug(slug) || !(1..=50).contains(&name.chars().count()) {
        return Err(ServiceError::Invalid(
            "Slug chỉ gồm a-z, 0-9, dấu gạch ngang (≤35 ký tự); tên 1–50 ký tự",
        ));
    }
    let id = Uuid::now_v7();
    let r = sqlx::query("INSERT INTO tags(id, community_id, slug, name) VALUES ($1,$2,$3,$4) ON CONFLICT (community_id, slug) DO NOTHING").bind(id).bind(community_id).bind(slug).bind(name).execute(&mut *tx).await?;
    if r.rows_affected() == 0 {
        return Err(ServiceError::Conflict("Tag đã tồn tại"));
    }
    tx.commit().await?;
    Ok(TagItem {
        id,
        slug: slug.into(),
        name: name.into(),
    })
}

pub async fn delete_tag(db: &Db, user_id: Uuid, tag_id: Uuid) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let community_id: Uuid = sqlx::query_scalar("SELECT community_id FROM tags WHERE id = $1")
        .bind(tag_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    let t = Target {
        status: ContentStatus::Open,
        is_author: false,
    };
    if !can(&actor, Action::Read, &t) {
        return Err(ServiceError::NotFound);
    }
    if !can(&actor, Action::Administer, &t) {
        return Err(ServiceError::Forbidden);
    }
    sqlx::query("DELETE FROM tags WHERE id = $1")
        .bind(tag_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
