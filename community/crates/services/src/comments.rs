//! Bình luận một cấp dưới câu hỏi hoặc câu trả lời (văn bản thuần, 2–600 ký tự).
use domain::policy::{Action, Target, can};
use serde::Serialize;
use store::{Db, outbox};
use uuid::Uuid;

use crate::{
    common::*,
    qa::{Created, ServiceError, request_hash},
};

#[derive(Debug, Clone, Copy)]
pub enum Parent {
    Question(Uuid),
    Answer(Uuid),
}

impl Parent {
    fn tag(self) -> (&'static str, Uuid) {
        match self {
            Parent::Question(i) => ("question", i),
            Parent::Answer(i) => ("answer", i),
        }
    }
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct CommentView {
    pub id: Uuid,
    pub author_id: Uuid,
    pub author_name: String,
    /// Văn bản thuần: client phải hiển thị bằng text node.
    pub body: String,
    pub status: String,
    pub created_at: String,
}

/// (community_id, trạng thái, tác giả) của cha.
async fn parent_info(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    p: Parent,
) -> Result<(Uuid, String, Uuid), ServiceError> {
    let (sql, id) = match p {
        Parent::Question(i) => (
            "SELECT community_id, status, author_id FROM questions WHERE id = $1",
            i,
        ),
        Parent::Answer(i) => (
            "SELECT community_id, status, author_id FROM answers WHERE id = $1",
            i,
        ),
    };
    sqlx::query_as(sql)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ServiceError::NotFound)
}

const C_VIEW_SQL: &str = "SELECT c.id, c.author_id, u.display_name AS author_name, c.body, c.status, c.created_at::text AS created_at
    FROM comments c JOIN users u ON u.id = c.author_id";

pub async fn create_comment(
    db: &Db,
    user_id: Uuid,
    parent: Parent,
    body: &str,
    idem: Option<&str>,
) -> Result<Created, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (community_id, pstatus, pauthor) = parent_info(&mut tx, parent).await?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    let target = Target {
        status: status_of(&pstatus),
        is_author: pauthor == user_id,
    };
    if !can(&actor, Action::Read, &target) {
        return Err(ServiceError::NotFound);
    }
    if !can(&actor, Action::Create, &target) {
        return Err(ServiceError::Forbidden);
    }
    let body = body.trim();
    if !(COMMENT_MIN..=COMMENT_MAX).contains(&body.chars().count()) {
        return Err(ServiceError::Invalid("Bình luận phải từ 2 đến 600 ký tự"));
    }
    let (kind, pid) = parent.tag();
    if let Some(key) = idem {
        let hash = request_hash(&["create_comment", kind, &pid.to_string(), body]);
        if let Begin::Replay(v) = idem_begin(&mut tx, user_id, key, &hash).await? {
            return Ok(Created {
                view: v,
                replayed: true,
            });
        }
    }
    let id = Uuid::now_v7();
    let (qid, aid) = match parent {
        Parent::Question(i) => (Some(i), None),
        Parent::Answer(i) => (None, Some(i)),
    };
    sqlx::query("INSERT INTO comments(id,community_id,question_id,answer_id,author_id,body) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(id)
        .bind(community_id)
        .bind(qid)
        .bind(aid)
        .bind(user_id)
        .bind(body)
        .execute(&mut *tx)
        .await?;
    outbox::enqueue(&mut tx, "comment.created", &serde_json::json!({ "comment_id": id, "parent_kind": kind, "parent_id": pid, "community_id": community_id, "author_id": user_id })).await?;
    let view: CommentView = sqlx::query_as(&format!("{C_VIEW_SQL} WHERE c.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let view = serde_json::to_value(view).map_err(|_| ServiceError::Invalid("serialize"))?;
    if let Some(key) = idem {
        idem_finish(&mut tx, user_id, key, &view).await?;
    }
    tx.commit().await?;
    Ok(Created {
        view,
        replayed: false,
    })
}

pub async fn list_comments(
    db: &Db,
    user_id: Uuid,
    parent: Parent,
) -> Result<Vec<CommentView>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (community_id, pstatus, pauthor) = parent_info(&mut tx, parent).await?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    if !can(
        &actor,
        Action::Read,
        &Target {
            status: status_of(&pstatus),
            is_author: pauthor == user_id,
        },
    ) {
        return Err(ServiceError::NotFound);
    }
    let (col, id) = match parent {
        Parent::Question(i) => ("c.question_id", i),
        Parent::Answer(i) => ("c.answer_id", i),
    };
    let rows: Vec<CommentView> = sqlx::query_as(&format!(
        "{C_VIEW_SQL} WHERE {col} = $1 ORDER BY c.created_at, c.id"
    ))
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows
        .into_iter()
        .filter(|c| {
            can(
                &actor,
                Action::Read,
                &Target {
                    status: status_of(&c.status),
                    is_author: c.author_id == user_id,
                },
            )
        })
        .collect())
}

pub async fn delete_comment(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    reason: Option<&str>,
) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let row: Option<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT community_id, author_id, status FROM comments WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let (community_id, author, status) = row.ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    let target = Target {
        status: status_of(&status),
        is_author: author == user_id,
    };
    let staff = authorize_delete(&actor, &target, false)?;
    let reason = if staff {
        Some(require_reason(reason)?)
    } else {
        None
    };
    if status == "deleted" {
        return Ok(());
    }
    let n = sqlx::query("UPDATE comments SET status='deleted' WHERE id=$1 AND status=$2")
        .bind(id)
        .bind(&status)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    if let Some(r) = reason {
        modlog(&mut tx, community_id, user_id, "remove", "comment", id, r).await?;
    }
    tx.commit().await?;
    Ok(())
}
