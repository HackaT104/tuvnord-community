//! Trả lời: tạo, liệt kê, sửa, xóa mềm, lịch sử sửa.
use domain::policy::{Action, Target, can};
use serde::Serialize;
use store::{Db, outbox};
use uuid::Uuid;

use crate::{
    common::*,
    qa::{Created, RevisionView, ServiceError, request_hash},
};

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct AnswerView {
    pub id: Uuid,
    pub question_id: Uuid,
    pub author_id: Uuid,
    pub author_name: String,
    pub body_html: String,
    pub status: String,
    pub score: i32,
    pub created_at: String,
    pub updated_at: String,
}

const A_VIEW_SQL: &str = "SELECT a.id, a.question_id, a.author_id, u.display_name AS author_name, a.body_html, a.status, a.score,
    a.created_at::text AS created_at, a.updated_at::text AS updated_at FROM answers a JOIN users u ON u.id = a.author_id";

pub async fn create_answer(
    db: &Db,
    user_id: Uuid,
    question_id: Uuid,
    body_md: &str,
    idem: Option<&str>,
) -> Result<Created, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let q: Option<(Uuid, String, Uuid)> =
        sqlx::query_as("SELECT community_id, status, author_id FROM questions WHERE id = $1")
            .bind(question_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (community_id, qstatus, qauthor) = q.ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    let target = Target {
        status: status_of(&qstatus),
        is_author: qauthor == user_id,
    };
    if !can(&actor, Action::Read, &target) {
        return Err(ServiceError::NotFound);
    }
    // Chỉ trả lời được câu hỏi đang mở (policy Create yêu cầu Open); đóng/…⇒ 403.
    if !can(&actor, Action::Create, &target) {
        return Err(ServiceError::Forbidden);
    }
    check_body(body_md, ANSWER_MIN)?;
    if let Some(key) = idem {
        let hash = request_hash(&["create_answer", &question_id.to_string(), body_md]);
        if let Begin::Replay(v) = idem_begin(&mut tx, user_id, key, &hash).await? {
            return Ok(Created {
                view: v,
                replayed: true,
            });
        }
    }
    let id = Uuid::now_v7();
    let html =
        crate::attachments::render(&mut tx, user_id, community_id, "answer", id, body_md).await?;
    let pending =
        crate::moderation::needs_premod(&mut tx, &actor, community_id, user_id, None).await?;
    sqlx::query("INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html,status) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(id)
        .bind(question_id)
        .bind(community_id)
        .bind(user_id)
        .bind(body_md)
        .bind(&html)
        .bind(if pending { "pending" } else { "visible" })
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO content_revisions(answer_id, editor_id, body_md) VALUES ($1,$2,$3)")
        .bind(id)
        .bind(user_id)
        .bind(body_md)
        .execute(&mut *tx)
        .await?;
    if pending {
        // Chưa tính vào answer_count và chưa phát sự kiện; làm cả hai khi được duyệt.
        crate::moderation::submit_premod(
            &mut tx,
            community_id,
            crate::moderation::Kind::Answer,
            id,
        )
        .await?;
    } else {
        // Tăng nguyên tử: không cần khóa tường minh.
        sqlx::query("UPDATE questions SET answer_count = answer_count + 1, last_activity_at = now() WHERE id = $1").bind(question_id).execute(&mut *tx).await?;
        outbox::enqueue(&mut tx, "answer.created", &serde_json::json!({ "answer_id": id, "question_id": question_id, "community_id": community_id, "author_id": user_id })).await?;
    }
    let view: AnswerView = sqlx::query_as(&format!("{A_VIEW_SQL} WHERE a.id = $1"))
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

pub async fn list_answers(
    db: &Db,
    user_id: Uuid,
    question_id: Uuid,
) -> Result<Vec<AnswerView>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let q: Option<(Uuid, String, Uuid)> =
        sqlx::query_as("SELECT community_id, status, author_id FROM questions WHERE id = $1")
            .bind(question_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (community_id, qstatus, qauthor) = q.ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    if !can(
        &actor,
        Action::Read,
        &Target {
            status: status_of(&qstatus),
            is_author: qauthor == user_id,
        },
    ) {
        return Err(ServiceError::NotFound);
    }
    let rows: Vec<AnswerView> = sqlx::query_as(&format!(
        "{A_VIEW_SQL} WHERE a.question_id = $1 ORDER BY a.score DESC, a.created_at, a.id"
    ))
    .bind(question_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows
        .into_iter()
        .filter(|a| {
            can(
                &actor,
                Action::Read,
                &Target {
                    status: status_of(&a.status),
                    is_author: a.author_id == user_id,
                },
            )
        })
        .collect())
}

async fn load(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<(AnswerView, Uuid, domain::policy::Actor, Target), ServiceError> {
    let view: AnswerView = sqlx::query_as(&format!("{A_VIEW_SQL} WHERE a.id = $1"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let community_id: Uuid = sqlx::query_scalar("SELECT community_id FROM answers WHERE id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
    let actor = actor_for(tx, user_id, community_id).await?;
    let target = Target {
        status: status_of(&view.status),
        is_author: view.author_id == user_id,
    };
    if !can(&actor, Action::Read, &target) {
        return Err(ServiceError::NotFound);
    }
    Ok((view, community_id, actor, target))
}

/// Lỗi `NotFound` nếu người dùng không xem được nội dung này (dùng khi tải tệp đính kèm).
pub(crate) async fn check_readable(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<(), ServiceError> {
    let (view, _, _, _) = load(tx, user_id, id).await?;
    crate::qa::check_readable(tx, user_id, view.question_id).await?;
    Ok(())
}

pub async fn update_answer(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    body_md: &str,
) -> Result<AnswerView, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, community_id, actor, target) = load(&mut tx, user_id, id).await?;
    authorize_edit(&actor, &target)?;
    check_body(body_md, ANSWER_MIN)?;
    let old: String = sqlx::query_scalar("SELECT body_md FROM answers WHERE id=$1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if old == body_md {
        return Ok(view);
    }
    let html =
        crate::attachments::rerender(&mut tx, user_id, community_id, "answer", id, body_md).await?;
    let n = sqlx::query(
        "UPDATE answers SET body_md=$2, body_html=$3, updated_at=now() WHERE id=$1 AND status=$4",
    )
    .bind(id)
    .bind(body_md)
    .bind(html)
    .bind(&view.status)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    sqlx::query("INSERT INTO content_revisions(answer_id, editor_id, body_md) VALUES ($1,$2,$3)")
        .bind(id)
        .bind(user_id)
        .bind(body_md)
        .execute(&mut *tx)
        .await?;
    let out: AnswerView = sqlx::query_as(&format!("{A_VIEW_SQL} WHERE a.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(out)
}

pub async fn delete_answer(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    reason: Option<&str>,
) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, community_id, actor, target) = load(&mut tx, user_id, id).await?;
    let staff = authorize_delete(&actor, &target, false)?;
    let reason = if staff {
        Some(require_reason(reason)?)
    } else {
        None
    };
    if view.status == "deleted" {
        return Ok(());
    }
    let n = sqlx::query(
        "UPDATE answers SET status='deleted', updated_at=now() WHERE id=$1 AND status=$2",
    )
    .bind(id)
    .bind(&view.status)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    // Câu trả lời đã xóa không còn là đáp án được chấp nhận.
    sqlx::query(
        "UPDATE questions SET accepted_answer_id = NULL WHERE id=$1 AND accepted_answer_id=$2",
    )
    .bind(view.question_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if view.status == "visible" {
        sqlx::query(
            "UPDATE questions SET answer_count = answer_count - 1 WHERE id=$1 AND answer_count > 0",
        )
        .bind(view.question_id)
        .execute(&mut *tx)
        .await?;
    }
    if let Some(r) = reason {
        modlog(&mut tx, community_id, user_id, "remove", "answer", id, r).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn answer_revisions(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
) -> Result<Vec<RevisionView>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    load(&mut tx, user_id, id).await?;
    let rows = sqlx::query_as::<_, RevisionView>(
        "SELECT r.id, r.editor_id, u.display_name AS editor_name, r.title, r.body_md, r.created_at::text AS created_at
         FROM content_revisions r JOIN users u ON u.id = r.editor_id WHERE r.answer_id = $1 AND r.state = 'applied' ORDER BY r.id",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows)
}
