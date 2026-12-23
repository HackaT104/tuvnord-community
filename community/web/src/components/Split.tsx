import { useState } from "react";
import { Link, Outlet, useLocation, useMatch, useSearchParams } from "react-router-dom";
import { Composer } from "@/components/Composer";
import { Highlights } from "@/components/Highlights";
import { Initials } from "@/components/Initials";
import { useCommunities, useOpened } from "@/components/Shell";
import { Button } from "@/components/ui/button";
import { h2Cls } from "@/components/ui/kit";
import { describe } from "@/lib/labels";
import { QuestionList } from "@/pages/CommunityPage";
import { TopicList } from "@/pages/ForumPages";

interface Source { kind: "q" | "t"; id: string; tag: string }

/**
 * Hỏi & Đáp và Diễn đàn: danh sách bên trái, nội dung bên phải (mobile: từng màn một).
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
    <div className="lg:flex lg:h-full">
      <div className={`${index ? "" : "max-lg:hidden"} relative border-border bg-surface px-4 py-6 lg:w-[21rem] lg:shrink-0 lg:overflow-y-auto lg:border-r lg:px-5 xl:w-[24rem]`}>
        {next && <List key={`${kind}${next.id}${version}`} id={next.id} tag={tag} index={index} />}
      </div>
      <div key={pathname} className="relative min-w-0 flex-1 px-4 py-6 lg:overflow-y-auto lg:px-8 lg:py-8"><div className="mx-auto max-w-[780px]">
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
  return (
    <div className="grid gap-7 max-lg:border-t max-lg:border-border max-lg:pt-7">
      {c && (
        <div className="flex flex-wrap items-center gap-4">
          <Initials id={c.id} name={c.name} square className="!h-20 !w-20 !rounded-2xl !text-2xl" />
          <div className="min-w-0 flex-1 basis-52"><h2 className="break-words font-serif text-xl font-semibold leading-snug">{c.name}</h2><p className="mt-0.5 text-sm text-muted">{describe(c)}</p></div>
          <div className="flex flex-wrap gap-2"><Button asChild variant="secondary"><Link to={`/c/${id}/chat`}>Vào phòng trò chuyện</Link></Button></div>
        </div>
      )}
      {c?.access === "full" && <div><h2 className={`${h2Cls} sr-only`}>Đăng bài</h2><Composer communities={[c]} kind={forum ? "t" : "q"} draftKey={id} /></div>}
      <Highlights community={id} />
    </div>
  );
}
