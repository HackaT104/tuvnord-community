import { useState } from "react";
import { Link, Outlet, useLocation, useMatch, useSearchParams } from "react-router-dom";
import { Composer } from "@/components/Composer";
import { Highlights, useHighlights } from "@/components/Highlights";
import { Icon } from "@/components/Icon";
import { Cover } from "@/components/Initials";
import { useCommunities, useOpened } from "@/components/Shell";
import { Button } from "@/components/ui/button";
import { cardCls, h2Cls, Stats } from "@/components/ui/kit";
import { describe, members } from "@/lib/labels";
import { QuestionList } from "@/pages/CommunityPage";
import { TopicList } from "@/pages/ForumPages";

interface Source { kind: "q" | "t"; id: string; tag: string }

/**
 * Hỏi & Đáp và Diễn đàn: danh sách bên trái, nội dung bên phải (mobile: từng màn một).
 * Từ lg: danh sách đứng yên và cuộn riêng, nội dung cuộn theo trang cùng chân trang.
 * Danh sách giữ nguyên vị trí cuộn và bộ lọc khi mở lần lượt nhiều bài. Vào thẳng /q/:id hay /t/:id thì cộng đồng chỉ biết sau khi bài tải xong.
 */
export function Split() {
  const { pathname } = useLocation();
  const [params] = useSearchParams();
  const { opened } = useOpened();
  const inUrl = useMatch("/c/:id/*")?.params.id;
  const inForum = useMatch("/c/:id/forum/*") !== null;
  const forumIndex = useMatch("/c/:id/forum") !== null;
  const qaIndex = useMatch("/c/:id") !== null;
  const forum = inForum || pathname.startsWith("/t/");
  const index = qaIndex || forumIndex;
  const [src, setSrc] = useState<Source | null>(null);
  const [prev, setPrev] = useState(pathname);
  const [version, setVersion] = useState(0);
  // Rời trang soạn bài ⇒ tải lại danh sách để thấy bài vừa đăng.
  if (prev !== pathname) { setPrev(pathname); if (/\/(ask|forum\/new)$/.test(prev)) setVersion(version + 1); }

  const kind = forum ? "t" : "q";
  const id = inUrl ?? (opened?.path === pathname ? opened.community : undefined) ?? src?.id;
  const tag = useTag(index && !forum, params.get("tag") ?? "", src, id);
  const next = id === undefined ? null : { kind, id, tag } as const;
  if (next && (src === null || src.kind !== next.kind || src.id !== next.id || src.tag !== next.tag)) setSrc(next);

  const List = kind === "q" ? QuestionList : TopicList;
  return (
    <div className="grid gap-3 p-3 sm:p-4 lg:flex lg:items-start lg:gap-4 lg:px-8">
      <div className={`${index ? "" : "max-lg:hidden"} ${cardCls} relative px-4 py-5 lg:sticky lg:top-4 lg:h-[calc(100cqh-2rem)] lg:w-[21rem] lg:shrink-0 lg:overflow-y-auto lg:px-5 xl:w-[24rem]`}>
        {next && <List key={`${kind}${next.id}${version}`} id={next.id} tag={tag} index={index} />}
      </div>
      <div key={pathname} className="relative min-w-0 flex-1"><div className="mx-auto max-w-[980px] lg:p-0.5">
        {index && inUrl ? <Overview key={inUrl} id={inUrl} forum={forum} /> : <Outlet />}
      </div></div>
    </div>
  );
}

/** Thẻ đang lọc lấy từ URL ở trang danh sách; mở một bài của cùng cộng đồng thì giữ bộ lọc cũ. */
function useTag(own: boolean, fromUrl: string, src: Source | null, id: string | undefined): string {
  return own ? fromUrl : src && src.id === id && src.kind === "q" ? src.tag : "";
}

function Overview({ id, forum }: { id: string; forum: boolean }) {
  const res = useCommunities();
  const c = res?.state === "ok" ? res.items.find((x) => x.id === id) : undefined;
  const h = useHighlights(id);
  return (
    <div className="grid gap-4">
      {c && (
        <section aria-labelledby="c-name" className={`${cardCls} overflow-hidden sm:flex`}>
          <Cover community={c} className="w-full self-start sm:w-64 sm:shrink-0 lg:w-72" />
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-4 p-5">
            <div className="min-w-0 flex-1 basis-52"><h2 id="c-name" className="break-words text-xl font-bold leading-snug">{c.name}</h2><p className="mt-0.5 text-sm text-muted">{members(c.member_count)} · {describe(c)}</p></div>
            <Button asChild variant="secondary"><Link to={`/c/${id}/chat`}><Icon name="chat" />Vào phòng trò chuyện</Link></Button>
          </div>
        </section>
      )}
      {c?.access === "full" && <div><h2 className={`${h2Cls} sr-only`}>Đăng bài</h2><Composer communities={[c]} kind={forum ? "t" : "q"} draftKey={id} /></div>}
      {h && <><Stats items={[["Câu hỏi", h.stats.questions], ["Thảo luận", h.stats.topics], ["Trả lời", h.stats.replies]]} /><Highlights h={h} /></>}
    </div>
  );
}
