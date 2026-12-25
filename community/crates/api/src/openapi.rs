//! Mô tả OpenAPI sinh từ mã (nguồn sự thật cho client TypeScript). `openapi.json` ở gốc workspace là bản chốt, có test đối chiếu.
use utoipa::{
    Modify, OpenApi,
    openapi::security::{ApiKey, ApiKeyValue, SecurityScheme},
};

struct Security;
impl Modify for Security {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(c) = openapi.components.as_mut() {
            c.add_security_scheme(
                "sessionCookie",
                SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(crate::session::COOKIE))),
            );
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(title = "TÜV NORD Learning Community API", version = "0.1.0"),
    paths(crate::healthz, crate::readyz, crate::session::me, crate::avatars::set_mine, crate::avatars::list, crate::session::logout, crate::qa::list, crate::qa::create, crate::qa::get_one, crate::qa::update, crate::qa::delete, crate::qa::revisions,
        crate::answers::list, crate::answers::create, crate::answers::update, crate::answers::delete, crate::answers::revisions,
        crate::comments::list_question, crate::comments::list_answer, crate::comments::create_question, crate::comments::create_answer, crate::comments::delete,
        crate::votes::vote_question, crate::votes::vote_answer, crate::votes::my_votes, crate::votes::accept, crate::votes::unaccept,
        crate::votes::list_tags, crate::votes::create_tag, crate::votes::delete_tag,
        crate::feed::list, crate::feed::highlights,
        crate::forum::list_categories, crate::forum::create_category, crate::forum::list_managed, crate::forum::update_category, crate::forum::delete_category, crate::forum::list_topics, crate::forum::create_topic, crate::forum::get_topic, crate::forum::moderate_topic,
        crate::forum::list_posts, crate::forum::create_post, crate::forum::update_post, crate::forum::delete_post, crate::forum::post_revisions,
        crate::forum::like_post, crate::forum::unlike_post, crate::forum::bookmark, crate::forum::unbookmark, crate::forum::my_state,
        crate::search::search, crate::search::similar,
        crate::moderation::flag, crate::moderation::moderate, crate::moderation::review_queue, crate::moderation::resolve, crate::moderation::list_sanctions, crate::moderation::create_sanction,
        crate::moderation::revoke_sanction, crate::moderation::modlog, crate::moderation::get_settings, crate::moderation::update_settings,
        crate::notify::list, crate::notify::unread_count, crate::notify::unread_by_community, crate::notify::mark_read, crate::notify::read_all, crate::notify::get_watch, crate::notify::set_watch, crate::notify::suggest_members, crate::chat::list_channels, crate::chat::create_channel, crate::chat::update_channel, crate::chat::mute_channel, crate::chat::list_topics, crate::chat::create_topic, crate::chat::get_topic, crate::chat::update_topic, crate::chat::mute_topic, crate::chat::mark_read, crate::chat::list_messages, crate::chat::send_message, crate::chat::edit_message, crate::chat::delete_message, crate::chat::add_reaction, crate::chat::remove_reaction, crate::chat::unread, crate::chat::inbox, crate::ws::ticket, crate::attachments::upload, crate::attachments::download, crate::attachments::scan_states, crate::attachments::delete,
        crate::communities::list, crate::communities::get_one, crate::covers::get),
    components(schemas(services::attachments::AttachmentView, services::attachments::ScanState, crate::ws::WsTicket, crate::chat::NewChannel, crate::chat::EditChannel, crate::chat::NewChatTopic, crate::chat::EditChatTopic, crate::chat::ChatBody, crate::chat::MuteState, crate::chat::ReadBody, crate::chat::ChatUnread,
        services::chat::ChannelView, services::chat::ChatTopicView, services::chat::ChatTopicPage, services::chat::ChatInboxItem, services::chat::ChatMessageView, services::chat::ReactionView, services::chat::ChatMessagePage, services::chat::ReadState,
        crate::error::ApiError, crate::session::MeResponse, crate::avatars::AvatarBody, services::avatar::UserAvatar, services::unread::CommunityUnread, crate::qa::NewQuestion, crate::qa::EditQuestion, crate::qa::DeleteBody, crate::answers::NewAnswer, crate::comments::NewComment, crate::votes::VoteBody, crate::votes::AcceptBody, crate::votes::NewTag,
        crate::forum::NewCategory, crate::forum::EditCategory, crate::forum::NewTopic, crate::forum::NewPost, crate::forum::EditPost, crate::forum::ModerateTopic,
        services::feed::FeedItem, services::feed::FeedPage, services::feed::HotDiscussion, services::feed::PopularTag, services::feed::Contributor, services::feed::Highlights, services::feed::FeedStats, services::feed::LastReply,
        services::forum::CategoryView, services::forum::ManagedCommunity, services::forum::TopicSummary, services::forum::TopicPage, services::forum::TopicView, services::forum::PostView, services::forum::PostPage, services::forum::LikeResult, services::forum::TopicState,
        crate::moderation::FlagBody, crate::moderation::ModerateBody, crate::moderation::ResolveBody, crate::moderation::SanctionBody, crate::moderation::RevokeBody, crate::moderation::SettingsBody,
        services::moderation::ReviewItemView, services::moderation::ReviewQueue, services::moderation::SanctionView, services::moderation::ModlogEntry, services::moderation::ModlogPage, services::moderation::ModerationSettings,
        crate::notify::WatchBody, crate::notify::WatchState, crate::notify::UnreadCount, crate::notify::ReadAllResult,
        services::notify::NotificationView, services::notify::NotificationPage, services::notify::MemberHit,
        services::search::SearchPage, services::search::SearchItem, services::search::SimilarQuestion,
        services::votes::VoteResult, services::votes::MyVotes, services::votes::TagItem, services::qa::TagView,
        services::qa::QuestionView, services::qa::QuestionSummary, services::qa::QuestionPage, services::qa::RevisionView, services::answers::AnswerView, services::comments::CommentView, services::community::MyCommunity)),
    modifiers(&Security)
)]
pub struct ApiDoc;

pub fn spec_json() -> String {
    ApiDoc::openapi().to_pretty_json().unwrap_or_default() + "\n"
}
