import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { Icon } from "@/components/Icon";
import { initials } from "@/components/Initials";
import { useMe } from "@/components/Shell";
import { ListSkeleton } from "@/components/States";
import { Button } from "@/components/ui/button";
import { cardCls, h1Cls } from "@/components/ui/kit";
import { AVATARS, saveAvatar, useAvatar } from "@/lib/avatars";

export function AvatarPage() {
  const me = useMe();
  if (me === null) return <div className="px-4"><ListSkeleton label="Đang tải…" /></div>;
  if (me.state !== "authenticated") return <p className="p-6">Hãy đăng nhập để chọn ảnh đại diện.</p>;
  return <Studio key={me.me.id} id={me.me.id} name={me.me.display_name} />;
}

/** Chọn một trong 24 ảnh dựng sẵn. Ảnh là hình phẳng nên không có đổi tóc, mắt, trang phục. */
function Studio({ id, name }: { id: string; name: string }) {
  const nav = useNavigate();
  const saved = useAvatar(id)?.key ?? null;
  // undefined = chưa đụng tới: theo ảnh đang lưu, kể cả khi nó tải về sau.
  const [mine, setMine] = useState<string | null | undefined>();
  const pick = mine === undefined ? saved : mine;
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const choose = (k: string | null) => { setMine(k); setNote(null); };
  const random = () => {
    const rest = AVATARS.filter((a) => a.key !== pick);
    choose(rest[Math.floor(Math.random() * rest.length)]?.key ?? null);
  };
  const save = async () => {
    setBusy(true);
    const r = await saveAvatar(id, pick);
    setBusy(false);
    setNote(r.ok ? { ok: true, text: "Đã lưu ảnh đại diện." } : { ok: false, text: r.message });
  };
  const url = AVATARS.find((a) => a.key === pick)?.url;
  return (
    <section aria-labelledby="av-title" className="mx-auto max-w-[1280px] px-3 py-6 sm:px-4 lg:px-8">
      <h1 id="av-title" className={h1Cls}>Ảnh đại diện</h1>
      <p className="mt-1 text-sm text-muted">Mọi người trong các cộng đồng của bạn sẽ thấy ảnh này cạnh tên bạn.</p>
      <div className="mt-5 grid gap-4 lg:grid-cols-[20rem_minmax(0,1fr)]">
        <div className={`${cardCls} flex flex-col items-center justify-center gap-5 p-6`}>
          {url ? <img src={url} alt={`Xem trước: ảnh số ${Number(pick)}`} className="h-44 w-44 rounded-full object-cover lg:h-56 lg:w-56" />
            : <div className="flex h-44 w-44 items-center justify-center rounded-full bg-tint text-6xl font-bold text-primary lg:h-56 lg:w-56"><span aria-hidden="true">{initials(name)}</span><span className="sr-only">Xem trước: chữ tắt tên</span></div>}
          <p className="max-w-full break-words text-center text-lg font-bold">{name}</p>
          <div className="flex flex-wrap justify-center gap-2">
            <Button type="button" variant="secondary" onClick={random}><Icon name="shuffle" />Ngẫu nhiên</Button>
            <Button type="button" variant="secondary" onClick={() => choose(null)}><Icon name="reset" />Dùng chữ tắt</Button>
          </div>
        </div>
        <fieldset className={`${cardCls} min-w-0 p-5`}>
          <legend className="sr-only">Chọn ảnh</legend>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(min(7rem,28%),1fr))] gap-3">
            {AVATARS.map((a) => (
              <label key={a.key} className="relative block cursor-pointer rounded-2xl border-2 border-transparent bg-soft p-2 hover:border-border-strong has-checked:border-primary has-checked:bg-tint has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-primary">
                <input type="radio" name="avatar" value={a.key} checked={pick === a.key} onChange={() => choose(a.key)} className="sr-only" />
                <img src={a.url} alt={`Ảnh số ${Number(a.key)}`} width={246} height={246} className="aspect-square h-auto w-full rounded-full object-cover" />
                {pick === a.key && <span className="absolute right-1.5 top-1.5 flex h-6 w-6 items-center justify-center rounded-full bg-primary text-on-primary"><Icon name="check" className="h-4 w-4" /></span>}
              </label>
            ))}
          </div>
        </fieldset>
      </div>
      <div className="mt-5 flex flex-wrap items-center justify-end gap-3">
        <p role="status" className={`mr-auto text-sm font-medium ${note?.ok === false ? "text-danger" : "text-success"}`}>{note?.text}</p>
        <Button type="button" variant="secondary" onClick={() => void nav("/")}>{note?.ok ? "Xong" : "Hủy"}</Button>
        <Button type="button" disabled={busy || pick === saved} onClick={() => void save()}>Lưu ảnh đại diện</Button>
      </div>
    </section>
  );
}
