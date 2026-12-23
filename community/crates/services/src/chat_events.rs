//! Sự kiện chat cho lớp realtime: ai được nhận (kiểm lại NGAY LÚC PHÁT) và mỗi người thấy gì.
//!
//! Nội dung luôn đọc lại từ DB lúc phát/phát lại (không phải lúc commit): tin đã bị gỡ trong lúc chờ sẽ ra "bia mộ".
//! Đọc nội dung dưới danh nghĩa một người nhận đã được kiểm quyền ⇒ RLS vẫn là lớp thứ hai.
use std::collections::{HashMap, HashSet};

use domain::policy::{Actor, Sanction, UserStatus, is_staff};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use store::{Db, actor::membership_actor};
use uuid::Uuid;

use crate::{
    chat::{M_SQL, MsgRow, load_reactions, view},
    qa::ServiceError,
};

/// Payload NOTIFY `chat_events` (migration 0007): chỉ định danh.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ChatEvent {
    pub event: String,
    pub p: EventIds,
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EventIds {
    pub community_id: Uuid,
    pub channel_id: Uuid,
    pub topic_id: Uuid,
    /// None với sự kiện chỉ về topic.
    pub uid: Option<Uuid>,
}

#[derive(Debug, Clone, Copy)]
pub struct Viewer {
    pub user: Uuid,
    pub actor: Actor,
}

/// Trong `sessions` (SHA-256 token), phiên nào ngay lúc này đọc được `channel`. Vắng mặt = không được.
pub async fn audience(
    db: &Db,
    channel: Uuid,
    sessions: &[Vec<u8>],
    idle_mins: i32,
) -> Result<HashMap<Vec<u8>, Viewer>, ServiceError> {
    let rows: Vec<(Vec<u8>, Uuid, String, String, String)> =
        sqlx::query_as("SELECT * FROM chat_audience($1, $2, $3)")
            .bind(channel)
            .bind(sessions)
            .bind(idle_mins)
            .fetch_all(db.pool())
            .await?;
    Ok(rows
        .into_iter()
        .map(|(hash, user, global, role, access)| {
            // Silence không ảnh hưởng quyền đọc; suspend/không active đã bị loại trong SQL.
            let actor =
                membership_actor(&global, UserStatus::Active, Sanction::None, &role, &access);
            (hash, Viewer { user, actor })
        })
        .collect())
}

/// Trong `channels`, kênh nào phiên này đọc được ngay lúc này. Một truy vấn cho mọi kênh, cùng quy tắc với `audience`.
pub async fn readable_channels(
    db: &Db,
    session: &[u8],
    channels: &[Uuid],
    idle_mins: i32,
) -> Result<HashSet<Uuid>, ServiceError> {
    if channels.is_empty() {
        return Ok(HashSet::new());
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT c FROM unnest($1::uuid[]) c WHERE EXISTS (SELECT 1 FROM chat_audience(c, ARRAY[$2::bytea], $3))",
    )
    .bind(channels)
    .bind(session)
    .bind(idle_mins)
    .fetch_all(db.pool())
    .await?;
    Ok(ids.into_iter().collect())
}

#[derive(Clone, sqlx::FromRow)]
struct TopicRow {
    id: Uuid,
    title: String,
    resolved: bool,
    created_by: Uuid,
    last_message_id: i64,
}

/// Nội dung hiện tại của một sự kiện; `for_viewer` áp quyền theo từng người.
pub struct Loaded {
    ev: ChatEvent,
    topic: TopicRow,
    msg: Option<MsgRow>,
}

/// Tối đa ba truy vấn cho cả lô. None ⇒ người đọc không (còn) thấy topic/tin này.
pub async fn load_many(
    tx: &mut Transaction<'_, Postgres>,
    evs: &[&ChatEvent],
) -> Result<Vec<Option<Loaded>>, ServiceError> {
    let topics: Vec<Uuid> = evs.iter().map(|e| e.p.topic_id).collect();
    let uids: Vec<Uuid> = evs.iter().filter_map(|e| e.p.uid).collect();
    let rows: Vec<TopicRow> = sqlx::query_as(
        "SELECT id, title, resolved, created_by, last_message_id FROM chat_topics WHERE id = ANY($1)",
    )
    .bind(&topics)
    .fetch_all(&mut **tx)
    .await?;
    let topics: HashMap<Uuid, TopicRow> = rows.into_iter().map(|t| (t.id, t)).collect();
    let mut rows: Vec<MsgRow> = if uids.is_empty() {
        vec![]
    } else {
        sqlx::query_as(&format!("{M_SQL} WHERE m.uid = ANY($1)"))
            .bind(&uids)
            .fetch_all(&mut **tx)
            .await?
    };
    load_reactions(tx, &mut rows).await?;
    let msgs: HashMap<Uuid, MsgRow> = rows.into_iter().map(|m| (m.uid, m)).collect();
    Ok(evs
        .iter()
        .map(|e| {
            let topic = topics.get(&e.p.topic_id)?.clone();
            let msg = match e.p.uid {
                None => None,
                Some(u) => Some(msgs.get(&u)?.clone()),
            };
            Some(Loaded {
                ev: (*e).clone(),
                topic,
                msg,
            })
        })
        .collect())
}

impl Loaded {
    /// Hai người cùng lớp này nhận nội dung giống hệt nhau (⇒ chỉ dựng JSON một lần).
    pub fn class(&self, v: &Viewer) -> (bool, bool, bool, u8) {
        let author = self.msg.as_ref().is_some_and(|m| m.author_id == v.user);
        let mask = self.msg.as_ref().map_or(0, |m| m.reaction_mask(v.user));
        (
            author,
            self.topic.created_by == v.user,
            is_staff(&v.actor),
            mask,
        )
    }

    /// None ⇒ người này không được biết sự kiện (cùng quy tắc với REST: topic chưa công khai, tin chờ duyệt).
    pub fn for_viewer(&self, id: &str, v: &Viewer) -> Option<Value> {
        let (author, creator, staff, _) = self.class(v);
        if self.topic.last_message_id == 0 && !creator && !staff {
            return None;
        }
        if self.msg.as_ref().is_some_and(|m| m.status == "pending") && !author && !staff {
            return None;
        }
        Some(json!({
            "type": "event", "id": id, "event": self.ev.event,
            "community_id": self.ev.p.community_id, "channel_id": self.ev.p.channel_id,
            "topic": { "id": self.ev.p.topic_id, "title": self.topic.title, "resolved": self.topic.resolved,
                       "last_message_id": self.topic.last_message_id },
            "message": self.msg.clone().map(|m| view(m, v.user, &v.actor)),
        }))
    }
}
