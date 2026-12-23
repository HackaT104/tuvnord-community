//! Tìm kiếm: parser cú pháp (tách khỏi engine), truy vấn FTS `simple`+unaccent luôn lọc quyền, snippet an toàn, gợi ý trùng lặp.
use serde::Serialize;
use store::Db;
use uuid::Uuid;

use crate::qa::ServiceError;

pub const MAX_QUERY_CHARS: usize = 200;
pub const MAX_TERMS: usize = 8;
pub const PAGE_DEFAULT: i64 = 20;
pub const PAGE_MAX: i64 = 50;
pub const OFFSET_MAX: i64 = 200;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub terms: Vec<String>,
    pub tag: Option<String>,
    pub user: Option<String>,
    /// "answered" = có đáp án được chấp nhận; "unanswered" = chưa có câu trả lời nào.
    pub answered: Option<&'static str>,
}

/// Tách token theo khoảng trắng, hỗ trợ "cụm trong ngoặc kép" và `user:"Tên Có Dấu Cách"`.
fn tokens(q: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut in_quote = false;
    for c in q.chars() {
        match c {
            '"' => in_quote = !in_quote,
            c if c.is_whitespace() && !in_quote => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn parse_query(q: &str) -> Result<Parsed, ServiceError> {
    if q.chars().count() > MAX_QUERY_CHARS {
        return Err(ServiceError::Invalid("Truy vấn tối đa 200 ký tự"));
    }
    let mut p = Parsed::default();
    for tok in tokens(q) {
        let lower = tok.to_lowercase();
        if let Some(v) = lower.strip_prefix("tag:").filter(|v| !v.is_empty()) {
            p.tag = Some(v.to_string());
        } else if let Some(v) = tok
            .get(..5)
            .filter(|h| h.eq_ignore_ascii_case("user:"))
            .map(|_| &tok[5..])
            .filter(|v| !v.is_empty())
        {
            p.user = Some(v.to_string());
        } else if lower == "is:answered" {
            p.answered = Some("answered");
        } else if lower == "is:unanswered" {
            p.answered = Some("unanswered");
        } else {
            // Từ thường (kể cả toán tử lạ như "foo:bar" — coi là chữ).
            p.terms.push(tok);
        }
    }
    if p.terms.len() > MAX_TERMS {
        return Err(ServiceError::Invalid("Tối đa 8 từ khóa"));
    }
    if p.terms.is_empty() && p.tag.is_none() && p.user.is_none() && p.answered.is_none() {
        return Err(ServiceError::Invalid("Truy vấn rỗng"));
    }
    Ok(p)
}

// ---------- Snippet ----------

fn fold_char(c: char) -> Option<char> {
    if ('\u{300}'..='\u{36f}').contains(&c) {
        return None; // dấu rời (NFD)
    }
    let c = c.to_lowercase().next().unwrap_or(c);
    Some(match c {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ'
        | 'ẫ' | 'ậ' => 'a',
        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở'
        | 'ỡ' | 'ợ' => 'o',
        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
        'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
        'đ' => 'd',
        c => c,
    })
}

fn fold(s: &str) -> Vec<(char, usize)> {
    s.chars()
        .enumerate()
        .filter_map(|(i, c)| fold_char(c).map(|f| (f, i)))
        .collect()
}

fn escape(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        c if c.is_control() => out.push(' '),
        c => out.push(c),
    }
}

/// HTML an toàn: mọi ký tự gốc bị escape, chỉ có thẻ `<mark>` do server chèn. So khớp không phân biệt hoa/thường và dấu tiếng Việt.
pub fn highlight(text: &str, terms: &[String], window: Option<(usize, usize)>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let folded = fold(text);
    let fterms: Vec<Vec<char>> = terms
        .iter()
        .map(|t| fold(t).into_iter().map(|(c, _)| c).collect())
        .filter(|t: &Vec<char>| !t.is_empty())
        .collect();
    let is_word = |c: char| c.is_alphanumeric();
    // Các đoạn khớp theo chỉ số ký tự gốc [start, end).
    let mut ranges: Vec<(usize, usize)> = vec![];
    for t in &fterms {
        let mut i = 0;
        while i + t.len() <= folded.len() {
            let hit = folded[i..i + t.len()]
                .iter()
                .map(|x| x.0)
                .eq(t.iter().copied());
            let before_ok = i == 0 || !is_word(folded[i - 1].0);
            let after_ok = i + t.len() == folded.len() || !is_word(folded[i + t.len()].0);
            if hit && before_ok && after_ok {
                let start = folded[i].1;
                let end = folded[i + t.len() - 1].1 + 1;
                ranges.push((start, end));
                i += t.len();
            } else {
                i += 1;
            }
        }
    }
    ranges.sort_unstable();
    let (lo, hi) = match window {
        Some((before, after)) => {
            let first = ranges.first().map_or(0, |r| r.0);
            (
                first.saturating_sub(before),
                (first + after).min(chars.len()),
            )
        }
        None => (0, chars.len()),
    };
    let mut out = String::new();
    if lo > 0 {
        out.push('…');
    }
    let mut idx = lo;
    let mut rs = ranges.iter().filter(|r| r.1 > lo && r.0 < hi).peekable();
    while idx < hi {
        if let Some(&&(s, e)) = rs.peek()
            && s <= idx
        {
            let e = e.min(hi);
            out.push_str("<mark>");
            for &c in &chars[idx.max(s)..e] {
                escape(&mut out, c);
            }
            out.push_str("</mark>");
            idx = e;
            rs.next();
            continue;
        }
        let next_start = rs.peek().map_or(hi, |r| r.0.clamp(idx + 1, hi));
        for &c in &chars[idx..next_start] {
            escape(&mut out, c);
        }
        idx = next_start;
    }
    if hi < chars.len() {
        out.push('…');
    }
    out
}

// ---------- Truy vấn ----------

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct RawHit {
    kind: String,
    id: Uuid,
    community_id: Uuid,
    question_id: Option<Uuid>,
    topic_id: Option<Uuid>,
    post_number: Option<i32>,
    title: String,
    body: String,
    rank: f32,
    created_at: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SearchItem {
    /// question | answer | topic | post
    pub kind: String,
    pub id: Uuid,
    pub community_id: Uuid,
    pub question_id: Option<Uuid>,
    pub topic_id: Option<Uuid>,
    pub post_number: Option<i32>,
    pub title: String,
    /// HTML an toàn (chỉ có `<mark>`).
    pub title_html: String,
    /// HTML an toàn (chỉ có `<mark>`).
    pub snippet_html: String,
    pub rank: f32,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SearchPage {
    pub items: Vec<SearchItem>,
    pub offset: i64,
    pub has_more: bool,
}

/// Các community mà người dùng được đọc *ngay lúc này*: membership còn hạn, tài khoản active, không bị suspend.
/// (RLS vẫn là lớp thứ hai, nhưng RLS không biết sanction/trạng thái tài khoản nên lọc ở đây.)
pub(crate) const ELIGIBLE_SQL: &str = "SELECT m.community_id FROM memberships m JOIN users u ON u.id = m.user_id AND u.status = 'active'
    WHERE m.user_id = $1 AND (m.valid_to IS NULL OR m.valid_to > now())
      AND NOT EXISTS (SELECT 1 FROM user_sanctions s WHERE s.user_id = m.user_id AND s.kind = 'suspend' AND s.revoked_at IS NULL
                      AND (s.expires_at IS NULL OR s.expires_at > now()) AND (s.community_id IS NULL OR s.community_id = m.community_id))";

/// Số ứng viên tối đa mỗi nhánh (mới nhất trước) trước khi xếp hạng ts_rank_cd. Với từ khóa rất phổ biến (khớp hàng chục nghìn dòng)
/// việc xếp hạng toàn bộ tốn >1 s; giới hạn này đổi lấy thiên lệch về nội dung mới. Từ hiếm không bị ảnh hưởng.
pub const CANDIDATE_CAP: i64 = 2000;

const SEARCH_SQL: &str = "
WITH hits AS (
  (SELECT 'question' AS kind, c.id, c.community_id, c.id AS question_id, NULL::uuid AS topic_id, NULL::int AS post_number, c.title,
          left(c.body_md, 4000) AS body, CASE WHEN $3 THEN ts_rank_cd(c.search_tsv, plainto_tsquery('simple', immutable_unaccent($2))) ELSE 0 END AS rank, c.created_at
   FROM (SELECT x.id, x.community_id, x.title, x.body_md, x.search_tsv, x.created_at, x.last_activity_at
         FROM questions x JOIN users u ON u.id = x.author_id
         WHERE x.community_id = ANY($1) AND x.status IN ('open','closed') AND (NOT $3 OR x.search_tsv @@ plainto_tsquery('simple', immutable_unaccent($2)))
           AND ($4::text IS NULL OR EXISTS (SELECT 1 FROM question_tags qt JOIN tags t ON t.id = qt.tag_id WHERE qt.question_id = x.id AND t.slug = $4))
           AND ($5::text IS NULL OR lower(immutable_unaccent(u.display_name)) = lower(immutable_unaccent($5)))
           AND ($6::text IS NULL OR ($6 = 'answered' AND x.accepted_answer_id IS NOT NULL) OR ($6 = 'unanswered' AND x.answer_count = 0))
         ORDER BY x.last_activity_at DESC, x.id DESC LIMIT $10) c
   ORDER BY rank DESC, c.created_at DESC LIMIT $7)
  UNION ALL
  (SELECT 'answer', c.id, c.community_id, c.question_id, NULL, NULL, c.title, left(c.body_md, 4000), ts_rank_cd(c.search_tsv, plainto_tsquery('simple', immutable_unaccent($2))), c.created_at
   FROM (SELECT a.id, a.community_id, a.question_id, a.body_md, a.search_tsv, a.created_at, x.title
         FROM answers a JOIN questions x ON x.id = a.question_id AND x.status IN ('open','closed') JOIN users u ON u.id = a.author_id
         WHERE $3 AND a.community_id = ANY($1) AND a.status = 'visible' AND a.search_tsv @@ plainto_tsquery('simple', immutable_unaccent($2))
           AND ($4::text IS NULL OR EXISTS (SELECT 1 FROM question_tags qt JOIN tags t ON t.id = qt.tag_id WHERE qt.question_id = x.id AND t.slug = $4))
           AND ($5::text IS NULL OR lower(immutable_unaccent(u.display_name)) = lower(immutable_unaccent($5)))
           AND ($6::text IS NULL OR ($6 = 'answered' AND x.accepted_answer_id IS NOT NULL) OR ($6 = 'unanswered' AND x.answer_count = 0))
         ORDER BY a.created_at DESC, a.id DESC LIMIT $10) c
   ORDER BY 9 DESC, c.created_at DESC LIMIT $7)
  UNION ALL
  (SELECT 'topic', c.id, c.community_id, NULL, c.id, NULL, c.title, '', ts_rank_cd(c.search_tsv, plainto_tsquery('simple', immutable_unaccent($2))), c.created_at
   FROM (SELECT t.id, t.community_id, t.title, t.search_tsv, t.created_at
         FROM topics t JOIN users u ON u.id = t.author_id
         WHERE $3 AND $4::text IS NULL AND $6::text IS NULL AND t.community_id = ANY($1) AND t.status IN ('open','closed','archived') AND t.search_tsv @@ plainto_tsquery('simple', immutable_unaccent($2))
           AND ($5::text IS NULL OR lower(immutable_unaccent(u.display_name)) = lower(immutable_unaccent($5)))
         ORDER BY t.created_at DESC, t.id DESC LIMIT $10) c
   ORDER BY 9 DESC, c.created_at DESC LIMIT $7)
  UNION ALL
  (SELECT 'post', c.id, c.community_id, NULL, c.topic_id, c.post_number, c.title, left(c.body_md, 4000), ts_rank_cd(c.search_tsv, plainto_tsquery('simple', immutable_unaccent($2))), c.created_at
   FROM (SELECT p.id, p.community_id, p.topic_id, p.post_number, p.body_md, p.search_tsv, p.created_at, t.title
         FROM posts p JOIN topics t ON t.id = p.topic_id AND t.status IN ('open','closed','archived') JOIN users u ON u.id = p.author_id
         WHERE $3 AND $4::text IS NULL AND $6::text IS NULL AND p.community_id = ANY($1) AND p.status = 'visible' AND p.search_tsv @@ plainto_tsquery('simple', immutable_unaccent($2))
           AND ($5::text IS NULL OR lower(immutable_unaccent(u.display_name)) = lower(immutable_unaccent($5)))
         ORDER BY p.created_at DESC, p.id DESC LIMIT $10) c
   ORDER BY 9 DESC, c.created_at DESC LIMIT $7)
)
SELECT kind, id, community_id, question_id, topic_id, post_number, title, body, rank::float4 AS rank, created_at::text AS created_at
FROM hits ORDER BY rank DESC, hits.created_at DESC, id OFFSET $8 LIMIT $9";

pub async fn search(
    db: &Db,
    user_id: Uuid,
    raw_query: &str,
    community_id: Option<Uuid>,
    offset: Option<i64>,
    limit: Option<i64>,
) -> Result<SearchPage, ServiceError> {
    let parsed = parse_query(raw_query)?;
    let limit = limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let offset = offset.unwrap_or(0).clamp(0, OFFSET_MAX);
    // Pool tìm kiếm không bị RLS ⇒ phạm vi quyền được tính ở đây và truyền tường minh vào mọi nhánh truy vấn.
    let pool = db.search_pool();
    let mut ids: Vec<Uuid> = sqlx::query_scalar(ELIGIBLE_SQL)
        .bind(user_id)
        .fetch_all(pool)
        .await?;
    if let Some(c) = community_id {
        if !ids.contains(&c) {
            return Err(ServiceError::NotFound); // không phải thành viên ≡ không tồn tại
        }
        ids = vec![c];
    }
    let has_terms = !parsed.terms.is_empty();
    let hits: Vec<RawHit> = sqlx::query_as(SEARCH_SQL)
        .bind(&ids)
        .bind(parsed.terms.join(" "))
        .bind(has_terms)
        .bind(parsed.tag.as_deref())
        .bind(parsed.user.as_deref())
        .bind(parsed.answered)
        .bind(offset + limit + 1)
        .bind(offset)
        .bind(limit + 1)
        .bind(CANDIDATE_CAP)
        // Không dùng prepared statement có tên: để planner luôn lập kế hoạch với giá trị thật (generic plan chọn sai khi từ khóa phổ biến).
        .persistent(false)
        .fetch_all(pool)
        .await?;
    let has_more = hits.len() as i64 > limit;
    let items = hits
        .into_iter()
        .take(limit as usize)
        .map(|h| {
            let snippet_html = if h.body.is_empty() {
                String::new()
            } else {
                highlight(
                    &crate::markdown::hide_file_refs(&h.body),
                    &parsed.terms,
                    Some((60, 160)),
                )
            };
            SearchItem {
                title_html: highlight(&h.title, &parsed.terms, None),
                snippet_html,
                kind: h.kind,
                id: h.id,
                community_id: h.community_id,
                question_id: h.question_id,
                topic_id: h.topic_id,
                post_number: h.post_number,
                title: h.title,
                rank: h.rank,
                created_at: h.created_at,
            }
        })
        .collect();
    Ok(SearchPage {
        items,
        offset,
        has_more,
    })
}

// ---------- Gợi ý câu hỏi tương tự ----------

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct SimilarQuestion {
    pub id: Uuid,
    pub title: String,
    pub answer_count: i32,
    pub has_accepted_answer: bool,
    pub similarity: f32,
}

/// Gợi ý khi gõ tiêu đề: `word_similarity` (pg_trgm) trên tiêu đề đã bỏ dấu ⇒ gõ không dấu / thiếu dấu vẫn khớp.
pub async fn similar_questions(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    title: &str,
) -> Result<Vec<SimilarQuestion>, ServiceError> {
    let title = title.trim();
    if !(4..=150).contains(&title.chars().count()) {
        return Err(ServiceError::Invalid(
            "Tiêu đề gợi ý phải từ 4 đến 150 ký tự",
        ));
    }
    // Cùng cơ chế với `search`: pool không RLS + kiểm quyền tường minh (thành viên hiện hành, không bị suspend).
    let pool = db.search_pool();
    let ids: Vec<Uuid> = sqlx::query_scalar(ELIGIBLE_SQL)
        .bind(user_id)
        .fetch_all(pool)
        .await?;
    if !ids.contains(&community_id) {
        return Err(ServiceError::NotFound);
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('pg_trgm.word_similarity_threshold', '0.5', true)")
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query_as(
        "SELECT q.id, q.title, q.answer_count, (q.accepted_answer_id IS NOT NULL) AS has_accepted_answer,
                word_similarity(immutable_unaccent($2), immutable_unaccent(q.title))::float4 AS similarity
         FROM questions q
         WHERE q.community_id = $1 AND q.status IN ('open','closed') AND immutable_unaccent($2) <% immutable_unaccent(q.title)
         ORDER BY similarity DESC, q.created_at DESC LIMIT 5",
    )
    .bind(community_id)
    .bind(title)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn parses_operators_and_terms() {
        let p = parse_query(r#"kiểm toán tag:iso-27001 user:"Nguyễn Văn A" is:answered"#).unwrap();
        assert_eq!(p.terms, vec!["kiểm", "toán"]);
        assert_eq!(
            (p.tag.as_deref(), p.user.as_deref(), p.answered),
            (Some("iso-27001"), Some("Nguyễn Văn A"), Some("answered"))
        );
        assert_eq!(
            parse_query("IS:Unanswered TAG:A").unwrap().answered,
            Some("unanswered")
        );
        // Toán tử lạ hoặc rỗng là chữ thường.
        assert_eq!(
            parse_query("foo:bar tag:").unwrap().terms,
            vec!["foo:bar", "tag:"]
        );
        assert_eq!(
            parse_query(r#""kiểm toán" nội bộ"#).unwrap().terms,
            ["kiểm toán", "nội", "bộ"]
        );
    }

    #[test]
    fn rejects_empty_long_and_too_many() {
        assert!(parse_query("   ").is_err());
        assert!(parse_query(&"a".repeat(201)).is_err());
        assert!(parse_query("a b c d e f g h i").is_err());
        assert!(parse_query("tag:x").is_ok(), "chỉ có bộ lọc vẫn hợp lệ");
    }

    #[test]
    fn highlight_matches_without_accents_and_escapes() {
        let h = highlight(
            "Quy trình Kiểm toán nội bộ <script>alert(1)</script>",
            &["kiem".into(), "toan".into()],
            None,
        );
        assert!(h.contains("<mark>Kiểm</mark> <mark>toán</mark>"), "{h}");
        assert!(!h.contains("<script"), "{h}");
        assert!(h.contains("&lt;script&gt;"));
        // Gõ có dấu khớp văn bản không dấu.
        assert!(highlight("kiem toan", &["kiểm".into()], None).contains("<mark>kiem</mark>"));
        // Khớp nguyên từ, không khớp một phần.
        assert!(!highlight("kiemtoan", &["kiem".into()], None).contains("<mark>"));
        // Dấu rời (NFD) vẫn khớp.
        assert!(highlight("kie\u{302}\u{301}m toan", &["kiem".into()], None).contains("<mark>"));
    }

    #[test]
    fn snippet_window_and_no_hit() {
        let long = format!("{} kiểm toán {}", "a ".repeat(200), "b ".repeat(200));
        let h = highlight(&long, &["kiem".into()], Some((60, 160)));
        assert!(h.starts_with('…') && h.ends_with('…') && h.contains("<mark>kiểm</mark>"));
        assert!(h.chars().count() < 260, "{}", h.chars().count());
        let h = highlight("không có gì", &["xyz".into()], Some((60, 160)));
        assert_eq!(h, "không có gì");
        assert_eq!(highlight("x", &[], None), "x");
    }
}
