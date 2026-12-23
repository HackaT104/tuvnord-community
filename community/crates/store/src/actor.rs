//! Nạp `Actor` (đầu vào của policy) cho một người dùng trong một community.
use domain::policy::{Access, Actor, CommunityRole, GlobalRole, Membership, Sanction, UserStatus};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

fn global_role(s: &str) -> GlobalRole {
    match s {
        "super_admin" => GlobalRole::SuperAdmin,
        "lms_admin" => GlobalRole::LmsAdmin,
        "instructor" => GlobalRole::Instructor,
        "org_manager" => GlobalRole::OrgManager,
        _ => GlobalRole::Learner,
    }
}
fn community_role(s: &str) -> CommunityRole {
    match s {
        "admin" => CommunityRole::Admin,
        "moderator" => CommunityRole::Moderator,
        "expert" => CommunityRole::Expert,
        _ => CommunityRole::Member,
    }
}

/// `Actor` từ dữ liệu đã nạp sẵn (kiểm quyền hàng loạt lúc phát realtime).
pub fn membership_actor(
    global: &str,
    status: UserStatus,
    sanction: Sanction,
    role: &str,
    access: &str,
) -> Actor {
    Actor {
        global: global_role(global),
        status,
        sanction,
        membership: Some(membership(role, access)),
    }
}
fn membership(role: &str, access: &str) -> Membership {
    Membership {
        role: community_role(role),
        access: if access == "readonly" {
            Access::ReadOnly
        } else {
            Access::Full
        },
    }
}

/// Sanction đang hiệu lực: chưa thu hồi, chưa hết hạn (kiểm lúc đọc), toàn hệ thống hoặc đúng community.
/// Mức nặng nhất thắng (suspend > silence).
pub async fn load_actor(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Option<Actor>, sqlx::Error> {
    let user: Option<(String, String)> =
        sqlx::query_as("SELECT role_cache, status FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await?;
    let Some((role, status)) = user else {
        return Ok(None);
    };
    let status = match status.as_str() {
        "active" => UserStatus::Active,
        "lms_disabled" => UserStatus::LmsDisabled,
        _ => UserStatus::Deleted,
    };
    let kinds: Vec<String> = sqlx::query_scalar(
        "SELECT kind FROM user_sanctions WHERE user_id = $1 AND (community_id IS NULL OR community_id = $2)
           AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())",
    )
    .bind(user_id)
    .bind(community_id)
    .fetch_all(&mut **tx)
    .await?;
    let sanction = if kinds.iter().any(|k| k == "suspend") {
        Sanction::Suspended
    } else if kinds.iter().any(|k| k == "silence") {
        Sanction::Silenced
    } else {
        Sanction::None
    };
    let m: Option<(String, String)> = sqlx::query_as(
        "SELECT role, access FROM memberships WHERE user_id = $1 AND community_id = $2 AND (valid_to IS NULL OR valid_to > now())",
    )
    .bind(user_id)
    .bind(community_id)
    .fetch_optional(&mut **tx)
    .await?;
    let membership = m.map(|(r, a)| membership(&r, &a));
    Ok(Some(Actor {
        global: global_role(&role),
        status,
        sanction,
        membership,
    }))
}
