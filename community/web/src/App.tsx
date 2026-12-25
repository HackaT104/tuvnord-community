import { useEffect, useState } from "react";
import { BrowserRouter, Link, Route, Routes } from "react-router-dom";
import { Shell } from "@/components/Shell";
import { Split } from "@/components/Split";
import { AvatarPage } from "@/pages/AvatarPage";
import { CategoriesPage } from "@/pages/CategoriesPage";
import { GroupsPage, MessagesPage } from "@/pages/GroupsPage";
import { HomePage } from "@/pages/HomePage";
import { AskPage } from "@/pages/CommunityPage";
import { NewTopicPage, TopicPage } from "@/pages/ForumPages";
import { ChatPage, ChatTopicRedirect } from "@/pages/chat/ChatPage";
import { ModerationPage } from "@/pages/ModerationPage";
import { NotificationsPage } from "@/pages/NotificationsPage";
import { SearchPage } from "@/pages/SearchPage";
import { QuestionPage } from "@/pages/QuestionPage";
import { fetchMe, type MeResult } from "@/lib/api";

function NotFound() {
  return (
    <section className="max-w-[720px] px-4 py-12 lg:px-10">
      <h1 className="text-3xl font-bold">Không tìm thấy trang</h1>
      <p className="mt-4"><Link className="text-primary underline" to="/">Về trang chủ</Link></p>
    </section>
  );
}

export default function App() {
  const [me, setMe] = useState<MeResult | null>(null);
  useEffect(() => {
    const ctl = new AbortController();
    void fetchMe(ctl.signal).then((r) => { if (!ctl.signal.aborted) setMe(r); });
    return () => ctl.abort();
  }, []);
  return (
    <BrowserRouter>
      <Shell me={me}>
        <Routes>
          <Route path="/" element={<HomePage me={me} />} />
          <Route element={<Split />}>
            <Route path="/groups" element={<GroupsPage />} />
            <Route path="/c/:id" element={null} />
            <Route path="/c/:id/forum" element={null} />
            <Route path="/c/:id/ask" element={<AskPage />} />
            <Route path="/c/:id/forum/new" element={<NewTopicPage />} />
            <Route path="/c/:id/moderation" element={<ModerationPage />} />
            <Route path="/q/:id" element={<QuestionPage />} />
            <Route path="/t/:id" element={<TopicPage />} />
          </Route>
          <Route path="/c/:id/chat/:channelId?/:topicId?" element={<ChatPage />} />
          <Route path="/chat-topics/:id" element={<ChatTopicRedirect />} />
          <Route path="/notifications" element={<NotificationsPage />} />
          <Route path="/messages" element={<MessagesPage />} />
          <Route path="/categories" element={<CategoriesPage />} />
          <Route path="/me/avatar" element={<AvatarPage />} />
          <Route path="/search" element={<SearchPage />} />
          <Route path="*" element={<NotFound />} />
        </Routes>
      </Shell>
    </BrowserRouter>
  );
}
