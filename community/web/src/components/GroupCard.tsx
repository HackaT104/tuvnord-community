import { Link } from "react-router-dom";
import { NewMark, useNameWeight } from "@/components/Communities";
import { Icon } from "@/components/Icon";
import { Cover } from "@/components/Initials";
import { cardCls } from "@/components/ui/kit";
import type { MyCommunity } from "@/lib/api";
import { describe, members } from "@/lib/labels";

/** Cả thẻ là một liên kết. */
export function GroupCard({ c }: { c: MyCommunity }) {
  const weight = useNameWeight();
  return (
    <li className={`${cardCls} group relative flex flex-col overflow-hidden hover:border-primary`}>
      <Cover community={c} className="w-full" />
      <div className="flex flex-1 items-center gap-4 px-5 py-4">
        <div className="min-w-0 flex-1">
          <h3 className={`line-clamp-2 break-words text-lg leading-normal ${weight(c.id)}`}><Link to={`/c/${c.id}`} className="after:absolute after:inset-0 after:rounded-2xl">{c.name}</Link></h3>
          <p className="mt-1 flex items-center gap-1.5 text-sm text-muted"><Icon name="people" className="h-4 w-4" />{members(c.member_count)}</p>
          <p className="mt-0.5 text-sm text-muted">{describe(c)}</p>
        </div>
        <NewMark id={c.id} />
        <Icon name="arrow" className="h-5 w-5 text-primary transition-transform group-hover:translate-x-1" />
      </div>
    </li>
  );
}
