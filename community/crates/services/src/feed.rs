//! Bảng tin trang chủ: gộp câu hỏi và chủ đề diễn đàn của các cộng đồng mà người xem là thành viên, và các khối tổng hợp bên cạnh.
//! Hai lớp quyền: điều kiện "cộng đồng của tôi" dùng chung (membership còn hạn, không bị đình chỉ, cộng đồng đang mở), và RLS của từng bảng.
use serde::Serialize;
use store::Db;
use uuid::Uuid;

use crate::{
    community::my_communities_from,
    forum::PAGE_MAX,
    qa::{PAGE_DEFAULT, ServiceError, TagView, decode_cursor, encode_cursor},
};

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct FeedItem {
    /// question | topic
    pub kind: String,
    pub id: Uuid,
    pub community_id: Uuid,
    pub community_name: String,
    pub author_id: Uuid,
    pub author_name: String,
    pub title: String,
    /// Trích đoạn văn bản thuần của câu hỏi hoặc bài mở đầu (≤ 240 ký tự); None khi bài mở đầu không còn công khai.
    pub excerpt: Option<String>,
    #[schema(value_type = Vec<TagView>)]
    pub tags: sqlx::types::Json<Vec<TagView>>,
    /// Điểm vote của câu hỏi, hoặc lượt thích của bài mở đầu.
    pub score: i32,
    /// Số trả lời (không tính bài mở đầu).
    pub reply_count: i32,
    pub has_accepted_answer: bool,
    pub closed: bool,
    pub activity_at: String,
    pub created_at: String,
    /// Tôi đã vote câu hỏi / thích bài mở đầu.
    pub my_vote: bool,
    /// Bài mở đầu của chủ đề (để thích ngay trên bảng tin); None với câu hỏi hoặc khi bài không còn công khai.
    pub first_post_id: Option<Uuid>,
    /// Trả lời công khai mới nhất.
    #[schema(value_type = Option<LastReply>)]
    pub last_reply: Option<sqlx::types::Json<LastReply>>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct LastReply {
    pub author_id: Uuid,
    pub author_name: String,
    pub excerpt: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct FeedPage {
    pub items: Vec<FeedItem>,
    /// Chuỗi mờ; truyền lại làm `cursor` để lấy trang kế. `null` nếu hết.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct HotDiscussion {
    /// question | topic
    pub kind: String,
    pub id: Uuid,
    pub title: String,
    pub reply_count: i32,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct PopularTag {
    pub community_id: Uuid,
    pub slug: String,
    pub name: String,
    pub questions: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct Contributor {
    pub user_id: Uuid,
    pub display_name: String,
    /// Số câu hỏi, câu trả lời và bài diễn đàn đang công khai trong 30 ngày gần nhất.
    pub contributions: i64,
}
/// Tổng nội dung công khai trong phạm vi đang xem.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct FeedStats {
    pub questions: i64,
    pub topics: i64,
    /// Trả lời câu hỏi và bài trong diễn đàn (không tính bài mở đầu).
    pub replies: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Highlights {
    /// Thảo luận còn mở có hoạt động trong 14 ngày, nhiều trả lời nhất.
    pub hot: Vec<HotDiscussion>,
    /// Thẻ gắn vào nhiều câu hỏi nhất trong 90 ngày.
    pub tags: Vec<PopularTag>,
    pub contributors: Vec<Contributor>,
    pub stats: FeedStats,
}

/// $1 = người xem, $2 = giới hạn một cộng đồng (NULL = tất cả của tôi).
const MINE: &str = concat!(
    "mine AS MATERIALIZED (SELECT c.id ",
    my_communities_from!(),
    " AND ($2::uuid IS NULL OR c.id = $2))"
);

/// Bỏ cú pháp Markdown thường gặp để làm dòng trích. Kết quả vẫn là văn bản không tin cậy: client phải escape.
fn excerpt(col: &str) -> String {
    format!(
        "left(btrim(regexp_replace(regexp_replace(left({col}, 1000), '!?\\[([^\\]]*)\\]\\([^)]*\\)', '\\1', 'g'), '[*`>#[:space:]]+', ' ', 'g')), 240)"
    )
}

/// Cộng đồng chỉ định mà không phải thành viên ⇒ 404, như mọi API khác.
async fn check_scope(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: Uuid,
    community: Option<Uuid>,
) -> Result<(), ServiceError> {
    if community.is_none() {
        return Ok(());
    }
    let ok: bool = sqlx::query_scalar(&format!("WITH {MINE} SELECT EXISTS (SELECT 1 FROM mine)"))
        .bind(user)
        .bind(community)
        .fetch_one(&mut **tx)
        .await?;
    if ok {
        Ok(())
    } else {
        Err(ServiceError::NotFound)
    }
}

pub async fn list(
    db: &Db,
    user: Uuid,
    community: Option<Uuid>,
    kind: Option<&str>,
    cursor: Option<&str>,
    limit: Option<i64>,
) -> Result<FeedPage, ServiceError> {
    if !matches!(kind, None | Some("question" | "topic")) {
        return Err(ServiceError::Invalid("kind phải là question hoặc topic"));
    }
    let limit = limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let (ts, cid) = cursor.map(decode_cursor).transpose()?.unzip();
    let mut tx = db.begin_as(user).await?;
    check_scope(&mut tx, user, community).await?;
    // Mỗi cộng đồng chỉ lấy tối đa một trang theo index rồi mới gộp; trích đoạn và thẻ tính sau khi đã chọn xong.
    let mut items: Vec<FeedItem> = sqlx::query_as(&format!(
        "WITH {MINE}, picked AS MATERIALIZED (
            SELECT * FROM (
              SELECT 'question' AS kind, q.* FROM mine CROSS JOIN LATERAL (SELECT q.id, q.last_activity_at AS at FROM questions q
                WHERE q.community_id = mine.id AND q.status IN ('open','closed') AND ($3::text IS NULL OR $3 = 'question')
                  AND ($4::text IS NULL OR (q.last_activity_at, q.id) < ($4::text::timestamptz, $5::uuid))
                ORDER BY q.last_activity_at DESC, q.id DESC LIMIT $6) q
              UNION ALL
              SELECT 'topic', t.* FROM mine CROSS JOIN LATERAL (SELECT t.id, t.last_post_at AS at FROM topics t
                WHERE t.community_id = mine.id AND t.status IN ('open','closed','archived') AND ($3::text IS NULL OR $3 = 'topic')
                  AND ($4::text IS NULL OR (t.last_post_at, t.id) < ($4::text::timestamptz, $5::uuid))
                ORDER BY t.last_post_at DESC, t.id DESC LIMIT $6) t
            ) u ORDER BY at DESC, id DESC LIMIT $6)
         SELECT p.kind, p.id, c.id AS community_id, c.name AS community_name, u.id AS author_id, u.display_name AS author_name,
            COALESCE(q.title, t.title) AS title, CASE WHEN p.kind = 'question' THEN {qx} ELSE {px} END AS excerpt,
            COALESCE((SELECT json_agg(json_build_object('slug', g.slug, 'name', g.name) ORDER BY g.slug)
                      FROM question_tags qt JOIN tags g ON g.id = qt.tag_id WHERE qt.question_id = q.id), '[]'::json) AS tags,
            COALESCE(q.score, f.like_count, 0) AS score, COALESCE(q.answer_count, GREATEST(t.post_count - 1, 0)) AS reply_count,
            (q.accepted_answer_id IS NOT NULL) AS has_accepted_answer, COALESCE(q.status, t.status) <> 'open' AS closed,
            p.at::text AS activity_at, COALESCE(q.created_at, t.created_at)::text AS created_at,
            CASE WHEN p.kind = 'question' THEN EXISTS (SELECT 1 FROM question_votes v WHERE v.user_id = $1 AND v.question_id = q.id AND v.value = 1)
                 ELSE EXISTS (SELECT 1 FROM post_likes l WHERE l.user_id = $1 AND l.post_id = f.id) END AS my_vote,
            f.id AS first_post_id,
            (SELECT json_build_object('author_id', ru.id, 'author_name', ru.display_name, 'excerpt', {rx}, 'created_at', r.created_at::text)
             FROM ((SELECT a.author_id, a.body_md, a.created_at FROM answers a WHERE a.question_id = q.id AND a.status = 'visible' ORDER BY a.created_at DESC, a.id DESC LIMIT 1)
                   UNION ALL
                   (SELECT b.author_id, b.body_md, b.created_at FROM posts b WHERE b.topic_id = t.id AND b.post_number > 1 AND b.status = 'visible' ORDER BY b.post_number DESC LIMIT 1)) r
             JOIN users ru ON ru.id = r.author_id) AS last_reply
         FROM picked p
         LEFT JOIN questions q ON p.kind = 'question' AND q.id = p.id
         LEFT JOIN topics t ON p.kind = 'topic' AND t.id = p.id
         LEFT JOIN posts f ON f.topic_id = t.id AND f.post_number = 1 AND f.status = 'visible'
         JOIN communities c ON c.id = COALESCE(q.community_id, t.community_id)
         JOIN users u ON u.id = COALESCE(q.author_id, t.author_id)
         ORDER BY p.at DESC, p.id DESC",
        qx = excerpt("q.body_md"),
        px = excerpt("f.body_md"),
        rx = excerpt("r.body_md"),
    ))
    .bind(user)
    .bind(community)
    .bind(kind)
    .bind(ts)
    .bind(cid)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    let more = items.len() as i64 > limit;
    items.truncate(limit as usize);
    let next_cursor = more
        .then(|| items.last().map(|i| encode_cursor(&i.activity_at, i.id)))
        .flatten();
    Ok(FeedPage { items, next_cursor })
}

pub async fn highlights(
    db: &Db,
    user: Uuid,
    community: Option<Uuid>,
) -> Result<Highlights, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    check_scope(&mut tx, user, community).await?;
    let hot = sqlx::query_as(&format!(
        "WITH {MINE} SELECT kind, id, title, reply_count FROM (
            SELECT 'question' AS kind, q.id, q.title, q.answer_count AS reply_count, q.last_activity_at AS at FROM questions q
              WHERE q.community_id IN (SELECT id FROM mine) AND q.status = 'open' AND q.last_activity_at > now() - interval '14 days'
            UNION ALL
            SELECT 'topic', t.id, t.title, t.post_count - 1, t.last_post_at FROM topics t
              WHERE t.community_id IN (SELECT id FROM mine) AND t.status = 'open' AND t.last_post_at > now() - interval '14 days'
         ) x WHERE reply_count > 0 ORDER BY reply_count DESC, at DESC, id LIMIT 5"
    ))
    .bind(user)
    .bind(community)
    .fetch_all(&mut *tx)
    .await?;
    let tags = sqlx::query_as(&format!(
        "WITH {MINE} SELECT g.community_id, g.slug, g.name, count(*) AS questions
         FROM questions q JOIN question_tags qt ON qt.question_id = q.id JOIN tags g ON g.id = qt.tag_id
         WHERE q.community_id IN (SELECT id FROM mine) AND q.status IN ('open','closed') AND q.last_activity_at > now() - interval '90 days'
         GROUP BY g.id, g.community_id, g.slug, g.name ORDER BY count(*) DESC, g.name, g.id LIMIT 8"
    ))
    .bind(user)
    .bind(community)
    .fetch_all(&mut *tx)
    .await?;
    // Bài mở đầu của chủ đề là một dòng trong posts nên chủ đề đã được tính; last_activity_at ≥ created_at nên dùng được index.
    let contributors = sqlx::query_as(&format!(
        "WITH {MINE} SELECT u.id AS user_id, u.display_name, count(*) AS contributions FROM (
            SELECT author_id FROM questions WHERE community_id IN (SELECT id FROM mine) AND status IN ('open','closed')
              AND last_activity_at > now() - interval '30 days' AND created_at > now() - interval '30 days'
            UNION ALL
            SELECT author_id FROM answers WHERE community_id IN (SELECT id FROM mine) AND status = 'visible' AND created_at > now() - interval '30 days'
            UNION ALL
            SELECT author_id FROM posts WHERE community_id IN (SELECT id FROM mine) AND status = 'visible' AND created_at > now() - interval '30 days'
         ) x JOIN users u ON u.id = x.author_id GROUP BY u.id, u.display_name ORDER BY count(*) DESC, u.display_name, u.id LIMIT 5"
    ))
    .bind(user)
    .bind(community)
    .fetch_all(&mut *tx)
    .await?;
    let stats = sqlx::query_as(&format!(
        "WITH {MINE} SELECT q.n AS questions, t.n AS topics, q.r + t.r AS replies FROM
            (SELECT count(*) AS n, coalesce(sum(answer_count), 0)::bigint AS r FROM questions
              WHERE community_id IN (SELECT id FROM mine) AND status IN ('open','closed')) q,
            (SELECT count(*) AS n, coalesce(sum(greatest(post_count - 1, 0)), 0)::bigint AS r FROM topics
              WHERE community_id IN (SELECT id FROM mine) AND status IN ('open','closed','archived')) t"
    ))
    .bind(user)
    .bind(community)
    .fetch_one(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(Highlights {
        hot,
        tags,
        contributors,
        stats,
    })
}
