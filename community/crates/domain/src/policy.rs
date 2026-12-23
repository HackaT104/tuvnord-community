//! Policy phân quyền thuần. Lớp 1 (ứng dụng); RLS trong DB là lớp 2.
//! Nguyên tắc: mặc định từ chối; "không thấy" và "không tồn tại" được gộp ở tầng API (404).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalRole {
    SuperAdmin,
    LmsAdmin,
    Instructor,
    Learner,
    OrgManager,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CommunityRole {
    Member,
    Expert,
    Moderator,
    Admin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Full,
    ReadOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserStatus {
    Active,
    LmsDisabled,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sanction {
    None,
    Silenced,
    Suspended,
}

/// Quan hệ của actor với một community (None = không phải thành viên còn hiệu lực).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Membership {
    pub role: CommunityRole,
    pub access: Access,
}

#[derive(Debug, Clone, Copy)]
pub struct Actor {
    pub global: GlobalRole,
    pub status: UserStatus,
    pub sanction: Sanction,
    pub membership: Option<Membership>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentStatus {
    Open,
    Closed,
    Pending,
    Hidden,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Read,
    Create,
    EditOwn,
    EditAny,
    Moderate,
    Administer,
}

#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub status: ContentStatus,
    pub is_author: bool,
}

fn active(a: &Actor) -> bool {
    a.status == UserStatus::Active && a.sanction != Sanction::Suspended
}

/// Super admin toàn cục được coi là admin mọi community (ánh xạ vai trò LMS; Proposed).
fn effective_role(a: &Actor) -> Option<CommunityRole> {
    if a.global == GlobalRole::SuperAdmin {
        return Some(CommunityRole::Admin);
    }
    a.membership.map(|m| m.role)
}

pub fn can(a: &Actor, action: Action, t: &Target) -> bool {
    if !active(a) {
        return false;
    }
    let Some(role) = effective_role(a) else {
        return false;
    };
    let full = a.global == GlobalRole::SuperAdmin
        || a.membership.is_some_and(|m| m.access == Access::Full);
    let staff = role >= CommunityRole::Moderator;
    // Nội dung chưa công khai chỉ tác giả và staff thấy.
    let visible = match t.status {
        ContentStatus::Open | ContentStatus::Closed => true,
        ContentStatus::Pending | ContentStatus::Hidden => t.is_author || staff,
        ContentStatus::Deleted => staff,
    };
    match action {
        Action::Read => visible,
        Action::Create => full && a.sanction == Sanction::None && t.status == ContentStatus::Open,
        Action::EditOwn => {
            full && a.sanction == Sanction::None
                && t.is_author
                && matches!(t.status, ContentStatus::Open | ContentStatus::Pending)
        }
        Action::EditAny => full && staff && visible,
        Action::Moderate => full && staff,
        Action::Administer => role == CommunityRole::Admin,
    }
}

fn writable(a: &Actor) -> bool {
    active(a)
        && a.sanction == Sanction::None
        && (a.global == GlobalRole::SuperAdmin
            || a.membership.is_some_and(|m| m.access == Access::Full))
        && effective_role(a).is_some()
}

/// Upvote: mọi thành viên ghi được; downvote (Proposed, chưa có reputation): chỉ Expert trở lên.
/// Cấm tự vote bài của mình. Việc xem được bài và trạng thái Open do `can` kiểm riêng.
pub fn can_vote(a: &Actor, value: i16, is_author: bool) -> bool {
    if is_author || !writable(a) {
        return false;
    }
    match value {
        1 => true,
        -1 => effective_role(a).is_some_and(|r| r >= CommunityRole::Expert),
        _ => false,
    }
}

/// Chấp nhận câu trả lời: tác giả câu hỏi, hoặc Expert trở lên của community.
pub fn can_accept(a: &Actor, is_question_author: bool) -> bool {
    writable(a)
        && (is_question_author || effective_role(a).is_some_and(|r| r >= CommunityRole::Expert))
}

/// Ai được mở topic mới trong một category (`categories.posting`). Vẫn cần quyền Create ở cấp community.
pub fn can_post_in_category(a: &Actor, posting: &str) -> bool {
    let Some(role) = effective_role(a) else {
        return false;
    };
    writable(a)
        && match posting {
            "everyone" => true,
            "experts" => role >= CommunityRole::Expert,
            "staff" => role >= CommunityRole::Moderator,
            _ => false,
        }
}

/// Báo cáo nội dung: thành viên ghi được (hành động có thể tự ẩn nội dung nên cần quyền ghi, kể cả với RLS).
pub fn can_flag(a: &Actor) -> bool {
    writable(a)
}

pub fn is_staff(a: &Actor) -> bool {
    active(a) && effective_role(a).is_some_and(|r| r >= CommunityRole::Moderator)
}

/// Miễn duyệt trước: Expert trở lên.
pub fn premod_exempt(a: &Actor) -> bool {
    effective_role(a).is_some_and(|r| r >= CommunityRole::Expert)
}

/// Silence/suspend: staff ghi được, chỉ với người có vai trò THẤP HƠN mình (không tự xử lý mình, không xử lý ngang cấp).
pub fn can_sanction(a: &Actor, target_role: CommunityRole) -> bool {
    writable(a)
        && effective_role(a).is_some_and(|r| r >= CommunityRole::Moderator && r > target_role)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn actor(role: Option<CommunityRole>, access: Access) -> Actor {
        Actor {
            global: GlobalRole::Learner,
            status: UserStatus::Active,
            sanction: Sanction::None,
            membership: role.map(|r| Membership { role: r, access }),
        }
    }
    fn open(author: bool) -> Target {
        Target {
            status: ContentStatus::Open,
            is_author: author,
        }
    }

    #[test]
    fn non_member_denied_everything() {
        let a = actor(None, Access::Full);
        for act in [Read, Create, EditOwn, EditAny, Moderate, Administer] {
            assert!(!can(&a, act, &open(true)), "{act:?}");
        }
    }
    #[test]
    fn member_matrix() {
        let a = actor(Some(CommunityRole::Member), Access::Full);
        assert!(can(&a, Read, &open(false)));
        assert!(can(&a, Create, &open(false)));
        assert!(can(&a, EditOwn, &open(true)));
        assert!(!can(&a, EditOwn, &open(false)));
        assert!(!can(&a, EditAny, &open(false)));
        assert!(!can(&a, Moderate, &open(false)));
        assert!(!can(&a, Administer, &open(false)));
    }
    #[test]
    fn readonly_membership_cannot_write() {
        let a = actor(Some(CommunityRole::Member), Access::ReadOnly);
        assert!(can(&a, Read, &open(false)));
        assert!(!can(&a, Create, &open(false)));
        assert!(!can(&a, EditOwn, &open(true)));
    }
    #[test]
    fn moderator_vs_admin() {
        let m = actor(Some(CommunityRole::Moderator), Access::Full);
        assert!(can(&m, Moderate, &open(false)) && can(&m, EditAny, &open(false)));
        assert!(!can(&m, Administer, &open(false)));
        let ad = actor(Some(CommunityRole::Admin), Access::Full);
        assert!(can(&ad, Administer, &open(false)));
    }
    #[test]
    fn hidden_visible_only_to_author_and_staff() {
        let hidden = |author| Target {
            status: ContentStatus::Hidden,
            is_author: author,
        };
        let mem = actor(Some(CommunityRole::Member), Access::Full);
        assert!(!can(&mem, Read, &hidden(false)));
        assert!(can(&mem, Read, &hidden(true)));
        assert!(can(
            &actor(Some(CommunityRole::Moderator), Access::Full),
            Read,
            &hidden(false)
        ));
    }
    #[test]
    fn deleted_only_staff() {
        let del = |author| Target {
            status: ContentStatus::Deleted,
            is_author: author,
        };
        assert!(!can(
            &actor(Some(CommunityRole::Member), Access::Full),
            Read,
            &del(true)
        ));
        assert!(can(
            &actor(Some(CommunityRole::Moderator), Access::Full),
            Read,
            &del(false)
        ));
    }
    #[test]
    fn closed_readable_not_creatable() {
        let closed = Target {
            status: ContentStatus::Closed,
            is_author: true,
        };
        let a = actor(Some(CommunityRole::Member), Access::Full);
        assert!(can(&a, Read, &closed));
        assert!(!can(&a, Create, &closed));
        assert!(!can(&a, EditOwn, &closed));
    }
    #[test]
    fn sanctions_and_status() {
        let mut a = actor(Some(CommunityRole::Member), Access::Full);
        a.sanction = Sanction::Silenced;
        assert!(can(&a, Read, &open(false)));
        assert!(!can(&a, Create, &open(false)));
        a.sanction = Sanction::Suspended;
        assert!(!can(&a, Read, &open(false)));
        a.sanction = Sanction::None;
        a.status = UserStatus::LmsDisabled;
        assert!(!can(&a, Read, &open(false)));
    }
    #[test]
    fn super_admin_without_membership_is_admin() {
        let mut a = actor(None, Access::Full);
        a.global = GlobalRole::SuperAdmin;
        assert!(can(&a, Administer, &open(false)) && can(&a, Create, &open(false)));
    }
    #[test]
    fn suspended_super_admin_denied() {
        let mut a = actor(None, Access::Full);
        a.global = GlobalRole::SuperAdmin;
        a.sanction = Sanction::Suspended;
        assert!(!can(&a, Read, &open(false)));
    }

    #[test]
    fn vote_and_accept_matrix() {
        let m = actor(Some(CommunityRole::Member), Access::Full);
        let e = actor(Some(CommunityRole::Expert), Access::Full);
        let ro = actor(Some(CommunityRole::Expert), Access::ReadOnly);
        let out = actor(None, Access::Full);
        assert!(can_vote(&m, 1, false) && !can_vote(&m, -1, false));
        assert!(
            can_vote(&e, -1, false) && !can_vote(&e, 1, true),
            "cấm tự vote"
        );
        assert!(!can_vote(&e, 0, false) && !can_vote(&e, 2, false));
        assert!(!can_vote(&ro, 1, false) && !can_vote(&out, 1, false));
        assert!(can_accept(&m, true) && !can_accept(&m, false));
        assert!(can_accept(&e, false) && !can_accept(&ro, true) && !can_accept(&out, true));
        let mut sil = m;
        sil.sanction = Sanction::Silenced;
        assert!(!can_vote(&sil, 1, false) && !can_accept(&sil, true));
    }

    #[test]
    fn category_posting_levels() {
        let m = actor(Some(CommunityRole::Member), Access::Full);
        let e = actor(Some(CommunityRole::Expert), Access::Full);
        let md = actor(Some(CommunityRole::Moderator), Access::Full);
        let ro = actor(Some(CommunityRole::Admin), Access::ReadOnly);
        assert!(
            can_post_in_category(&m, "everyone")
                && !can_post_in_category(&m, "experts")
                && !can_post_in_category(&m, "staff")
        );
        assert!(can_post_in_category(&e, "experts") && !can_post_in_category(&e, "staff"));
        assert!(can_post_in_category(&md, "staff"));
        assert!(!can_post_in_category(&ro, "everyone"), "chỉ đọc không đăng");
        assert!(!can_post_in_category(&md, "lạ"), "giá trị lạ ⇒ từ chối");
    }

    #[test]
    fn moderation_policy() {
        let m = actor(Some(CommunityRole::Moderator), Access::Full);
        let ad = actor(Some(CommunityRole::Admin), Access::Full);
        let mem = actor(Some(CommunityRole::Member), Access::Full);
        let ro = actor(Some(CommunityRole::Member), Access::ReadOnly);
        assert!(can_flag(&mem) && !can_flag(&ro) && !can_flag(&actor(None, Access::Full)));
        assert!(is_staff(&m) && is_staff(&ad) && !is_staff(&mem));
        assert!(can_sanction(&m, CommunityRole::Member) && can_sanction(&m, CommunityRole::Expert));
        assert!(
            !can_sanction(&m, CommunityRole::Moderator),
            "không xử lý ngang cấp"
        );
        assert!(!can_sanction(&m, CommunityRole::Admin));
        assert!(
            can_sanction(&ad, CommunityRole::Moderator) && !can_sanction(&ad, CommunityRole::Admin)
        );
        assert!(!can_sanction(&mem, CommunityRole::Member));
        assert!(!can_sanction(
            &actor(Some(CommunityRole::Moderator), Access::ReadOnly),
            CommunityRole::Member
        ));
        assert!(
            premod_exempt(&actor(Some(CommunityRole::Expert), Access::Full))
                && !premod_exempt(&mem)
        );
        let mut suspended = m;
        suspended.sanction = Sanction::Suspended;
        assert!(!is_staff(&suspended) && !can_sanction(&suspended, CommunityRole::Member));
    }
}
