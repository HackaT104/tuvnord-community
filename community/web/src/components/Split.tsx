import { useState } from "react";
import { Link, Outlet, useLocation, useMatch, useSearchParams } from "react-router-dom";
import { CommunityList } from "@/components/Communities";
import { Composer } from "@/components/Composer";
import { Highlights, useHighlights } from "@/components/Highlights";
import { Icon } from "@/components/Icon";
import { Cover } from "@/components/Initials";
import { useCommunities } from "@/components/Shell";
import { Button } from "@/components/ui/button";
import { cardCls, columnCls, Stats } from "@/components/ui/kit";
import type { MyCommunity } from "@/lib/api";
import { describe, members } from "@/lib/labels";
import { QuestionList } from "@/pages/CommunityPage";
import { TopicList } from "@/pages/ForumPages";

interface Source { kind: "q" | "t"; id: string; tag: string }

/**
 * Từ lg: cột trái là "Cộng đồng của tôi", đứng yên và cuộn riêng; nội dung bên phải cuộn theo trang cùng chân trang.
 * Dưới lg: cột trái nằm trong ngăn trượt (Shell), chỉ còn nội dung.
 * Danh sách câu hỏi/chủ đề được giữ lại (ẩn đi) khi mở một bài: bấm Quay lại thì còn nguyên bộ lọc và các trang đã tải thêm.
 */
export function Split() {
  const { pathname } = useLocation();
  const [params] = useSearchParams();
  const res = useCommunities();
  const id = useMatch("/c/:id/*")?.params.id;
  const forum = useMatch("/c/:id/forum") !== null;
  const index = useMatch("/c/:id") !== null || forum;
  const [src, setSrc] = useState<Source | null>(null);
  const [prev, setPrev] = useState(pathname);
  const [version, setVersion] = useState(0);
  // Rời trang soạn bài ⇒ tải lại danh sách để thấy bài vừa đăng.
  if (prev !== pathname) { setPrev(pathname); if (/\/(ask|forum\/new)$/.test(prev)) setVersion(version + 1); }
  if (index && id) {
    const kind = forum ? "t" : "q";
    const tag = forum ? "" : params.get("tag") ?? "";
    if (src === null || src.kind !== kind || src.id !== id || src.tag !== tag) setSrc({ kind, id, tag });
  }
  const c = res?.state === "ok" ? res.items.find((x) => x.id === id) : undefined;
  const List = src?.kind === "t" ? TopicList : QuestionList;
  return (
    <div className="p-3 sm:p-4 lg:flex lg:items-start lg:gap-4 lg:px-8">
      <div data-pane className={`${cardCls} ${columnCls} relative hidden p-2 lg:sticky lg:top-4 lg:block lg:max-h-[calc(100cqh-2rem)] lg:overflow-y-auto`}><CommunityList /></div>
      <div className="min-w-0 lg:flex-1">
        {index && c && <Banner c={c} />}
        <div className={index ? "grid items-start gap-4 xl:grid-cols-[minmax(0,1fr)_19rem]" : "hidden"}>
          <div className="grid min-w-0 gap-4">
            {index && c?.access === "full" && <Composer key={c.id} communities={[c]} kind={forum ? "t" : "q"} draftKey={c.id} />}
            <div className={`${cardCls} min-w-0 px-4 py-5 lg:px-5`}>{src && <List key={`${src.kind}${src.id}${version}`} id={src.id} tag={src.tag} index={index} />}</div>
          </div>
          {index && id && <Aside key={id} id={id} />}
        </div>
        {!index && <div key={pathname} className={pathname === "/groups" ? "" : "mx-auto max-w-[980px]"}><Outlet /></div>}
      </div>
    </div>
  );
}

function Banner({ c }: { c: MyCommunity }) {
  return (
    <section aria-labelledby="c-name" className={`${cardCls} mb-4 overflow-hidden sm:flex`}>
      <Cover community={c} className="w-full self-start sm:w-56 sm:shrink-0" />
      <div className="flex min-w-0 flex-1 flex-wrap items-center gap-4 p-5">
        <div className="min-w-0 flex-1 basis-52"><h2 id="c-name" className="break-words text-xl font-bold leading-snug">{c.name}</h2><p className="mt-0.5 text-sm text-muted">{members(c.member_count)} · {describe(c)}</p></div>
        <Button asChild variant="secondary"><Link to={`/c/${c.id}/chat`}><Icon name="chat" />Vào phòng trò chuyện</Link></Button>
      </div>
    </section>
  );
}

function Aside({ id }: { id: string }) {
  const h = useHighlights(id);
  if (!h) return null;
  return <aside aria-label="Nổi bật" className="grid min-w-0 gap-4"><Stats items={[["Câu hỏi", h.stats.questions], ["Thảo luận", h.stats.topics], ["Trả lời", h.stats.replies]]} /><Highlights h={h} /></aside>;
}
