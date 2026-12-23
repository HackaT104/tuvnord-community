// Tải API bằng dữ liệu giả (bench/seed_s9.sql). Dùng: node bench/load.mjs <base> <concurrency> <seconds> [scenario...]
// Phiên giả: cookie __Host-community_session=benchtoken<N> (N=1..3000; 1..60 là moderator).
const [base = "http://127.0.0.1:8099", CONC = "16", SECS = "20", ...only] = process.argv.slice(2);
const conc = +CONC, secs = +SECS;
const origin = base;
const H = (n) => ({ cookie: `__Host-community_session=benchtoken${n}`, origin });
const rnd = (n) => Math.floor(Math.random() * n);
const pick = (a) => a[rnd(a.length)];
const j = async (n, p) => { const r = await fetch(base + p, { headers: H(n) }); return r.ok ? r.json() : null; };

// --- Khởi tạo cache (không tính vào số đo) ---
const users = Array.from({ length: 600 }, (_, i) => 61 + i * 4); // user thường
const mods = Array.from({ length: 60 }, (_, i) => i + 1);
const ctx = new Map();
await Promise.all(users.concat(mods).map(async (n) => {
  const cs = await j(n, "/api/communities");
  if (!cs?.length) return;
  const c = pick(cs.filter((x) => x.kind !== "global")) ?? cs[0];
  const qs = await j(n, `/api/communities/${c.id}/questions`);
  const ts = await j(n, `/api/communities/${c.id}/topics`);
  ctx.set(n, { cs, c, q: qs?.items ?? [], cursor: qs?.next_cursor, t: ts?.items ?? [], modc: cs.filter((x) => x.role === "moderator") });
}));
const WORDS = ["kiem toan", "đánh giá rủi ro", "chất lượng", "an toàn thông tin", "tuân thủ pháp luật", "hồ sơ", "đào tạo nhân sự", "khắc phục"];

// --- Kịch bản: mỗi kịch bản là một "hành động người dùng" có thể gồm vài request tuần tự ---
const S = {
  me: (n) => ["GET /api/me", `/api/me`],
  communities: (n) => ["GET /api/communities", `/api/communities`],
  list: (n, x) => ["GET questions (trang 1)", `/api/communities/${x.c.id}/questions`],
  list_p2: (n, x) => x.cursor && ["GET questions (trang 2, cursor)", `/api/communities/${x.c.id}/questions?cursor=${encodeURIComponent(x.cursor)}`],
  list_tag: (n, x) => ["GET questions?tag=", `/api/communities/${x.c.id}/questions?tag=tag${1 + rnd(12)}`],
  question: (n, x) => x.q.length && ["GET question", `/api/questions/${pick(x.q).id}`],
  answers: (n, x) => x.q.length && ["GET answers", `/api/questions/${pick(x.q).id}/answers`],
  topics: (n, x) => ["GET topics", `/api/communities/${x.c.id}/topics`],
  posts: (n, x) => x.t.length && ["GET posts", `/api/topics/${pick(x.t).id}/posts`],
  search_one: (n, x) => ["GET search (1 community)", `/api/search?q=${encodeURIComponent(pick(WORDS))}&c=${x.c.id}`],
  search_all: (n) => ["GET search (mọi community)", `/api/search?q=${encodeURIComponent(pick(WORDS))}`],
  search_rare: (n, x) => ["GET search (từ hiếm, 1 community)", `/api/search?q=thuatngu${rnd(64) * 8}&c=${x.c.id}`],
  search_rare_all: (n) => ["GET search (từ hiếm, mọi community)", `/api/search?q=thuatngu${rnd(64) * 8}`],
  similar: (n, x) => ["GET similar-questions", `/api/communities/${x.c.id}/similar-questions?title=${encodeURIComponent("kiem toan noi bo " + pick(WORDS))}`],
  unread: (n) => ["GET unread-count", `/api/notifications/unread-count`],
  notifs: (n) => ["GET notifications", `/api/notifications?limit=20`],
  queue: (n, x) => x.modc.length && ["GET review-queue (mod)", `/api/communities/${pick(x.modc).id}/review-queue`],
  modlog: (n, x) => x.modc.length && ["GET modlog (mod)", `/api/communities/${pick(x.modc).id}/modlog`],
};
// Ghi (chỉ chạy khi nêu tên; dùng user thường để không vượt giới hạn 10 bài/giờ/user).
const body = (o) => ({ method: o.m, body: JSON.stringify(o.b), json: true });
Object.assign(S, {
  w_question: (n, x) => ["POST question", `/api/communities/${x.c.id}/questions`, body({ m: "POST", b: { title: "Câu hỏi đo tải " + crypto.randomUUID().slice(0, 8) + " về đánh giá rủi ro", body_md: "Nội dung **đo tải** kiểm toán nội bộ " + "chất lượng ".repeat(20), tags: [] } })],
  w_answer: (n, x) => x.q.length && ["POST answer", `/api/questions/${pick(x.q).id}/answers`, body({ m: "POST", b: { body_md: "Câu trả lời đo tải " + crypto.randomUUID() } })],
  w_comment: (n, x) => x.q.length && ["POST comment", `/api/questions/${pick(x.q).id}/comments`, body({ m: "POST", b: { body: "Bình luận đo tải " + crypto.randomUUID().slice(0, 8) } })],
  w_vote: (n, x) => x.q.length && ["PUT vote", `/api/questions/${pick(x.q).id}/vote`, body({ m: "PUT", b: { value: rnd(2) ? 1 : 0 } })],
  w_flag: (n, x) => x.q.length && ["POST flag", `/api/flags/question/${pick(x.q).id}`, body({ m: "POST", b: { reason: "Đo tải báo cáo" } })],
});
const MIX = { me: 3, communities: 3, list: 20, list_p2: 5, list_tag: 5, question: 15, answers: 15, topics: 4, posts: 4, search_one: 8, search_all: 5, search_rare: 6, search_rare_all: 4, similar: 3, unread: 10, notifs: 3, queue: 1, modlog: 1 };
const names = Object.keys(S).filter((k) => (only.length ? only.includes(k) : !k.startsWith("w_")));
const bag = names.flatMap((k) => Array(only.length ? 1 : MIX[k]).fill(k));

const lat = new Map(); const errs = new Map(); let total = 0;
const end = Date.now() + secs * 1000;
async function worker() {
  while (Date.now() < end) {
    const k = pick(bag);
    const isMod = k === "queue" || k === "modlog";
    const n = isMod ? pick(mods) : pick(users);
    const x = ctx.get(n); if (!x) continue;
    const t = S[k](n, x); if (!t) continue;
    const [label, path, init = {}] = t;
    const t0 = performance.now();
    let st = 0;
    try { const r = await fetch(base + path, { method: init.method, body: init.body, headers: { ...H(n), ...(init.json ? { "content-type": "application/json", "idempotency-key": crypto.randomUUID() } : {}) } }); st = r.status; await r.arrayBuffer(); } catch { st = -1; }
    const ms = performance.now() - t0;
    if (st >= 200 && st < 300) (lat.get(label) ?? lat.set(label, []).get(label)).push(ms); // chỉ tính yêu cầu thành công
    if (st === 503) await new Promise((r) => setTimeout(r, Number(process.env.BACKOFF_MS ?? 500))); // client thật lùi lại
    if (st !== 200 && !(init.method && st >= 200 && st < 300)) errs.set(`${label} → ${st}`, (errs.get(`${label} → ${st}`) ?? 0) + 1);
    total++;
  }
}
const t0 = Date.now();
await Promise.all(Array.from({ length: conc }, worker));
const dur = (Date.now() - t0) / 1000;
const q = (a, p) => a[Math.min(a.length - 1, Math.floor(p * a.length))];
console.log(`conc=${conc} dur=${dur.toFixed(1)}s total=${total} rps=${(total / dur).toFixed(0)}`);
console.log("| Endpoint | n | p50 ms | p95 ms | p99 ms | max ms |\n|---|---|---|---|---|---|");
for (const [k, a] of [...lat].sort()) { a.sort((x, y) => x - y); console.log(`| ${k} | ${a.length} | ${q(a, .5).toFixed(1)} | ${q(a, .95).toFixed(1)} | ${q(a, .99).toFixed(1)} | ${a.at(-1).toFixed(1)} |`); }
if (errs.size) console.log("LỖI/không-200:", JSON.stringify([...errs]));
