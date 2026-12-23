// Chạy bền (Phase 4 T8): tải HTTP trộn (đọc, ghi Q&A/diễn đàn, tìm kiếm, tải tệp) + lấy mẫu tài nguyên mỗi 10 giây.
// Chỉ chạy với DB giả bench_ws do bench/soak.sh dựng. Dùng: node bench/soak.mjs <giây> <req/giây> <thư mục ảnh> <tệp kết quả>
import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
const [secs, rps, dir, out] = [+process.argv[2], +process.argv[3], process.argv[4], process.argv[5]];
const base = "http://127.0.0.1:8099", pid = readFileSync("/tmp/bench_ws.pid", "utf8").trim();
const USERS = 2000, PER = 100, z = (n) => String(n).padStart(12, "0");
const rnd = (n) => Math.floor(Math.random() * n), pick = (a) => a[rnd(a.length)];
const community = (u) => `00000000-0000-4003-8000-${z(Math.floor(u / PER))}`;
const files = readdirSync(dir).map((f) => [f, readFileSync(`${dir}/${f}`)]);
const small = files.filter(([, b]) => b.length < 1e6), big = files.filter(([, b]) => b.length >= 1e6);
const known = Array.from({ length: USERS / PER }, () => ({ q: [], t: [] })); // id theo community
let lat = [], codes = {}, total = {}, inflight = 0;

async function call(u, name, method, path, body, raw) {
  const s = performance.now();
  try {
    const r = await fetch(base + path, { method, body: raw ?? (body && JSON.stringify(body)), signal: AbortSignal.timeout(40000),
      headers: { cookie: `__Host-community_session=load-${u}`, origin: "http://load.test", ...(body ? { "content-type": "application/json" } : {}) } });
    const text = Buffer.from(await r.arrayBuffer());
    lat.push([name, performance.now() - s]);
    if (r.status >= 400) codes[`${name} ${r.status}`] = (codes[`${name} ${r.status}`] ?? 0) + 1;
    total[name] = (total[name] ?? 0) + 1;
    return r.ok && r.headers.get("content-type")?.includes("json") ? JSON.parse(text) : null;
  } catch (e) { codes[`${name} ${e.name}`] = (codes[`${name} ${e.name}`] ?? 0) + 1; return null; }
}
const remember = (a, id) => { if (id) { a.push(id); if (a.length > 200) a.shift(); } };
const WORDS = ["kiem toan", "đánh giá rủi ro", "tài sản", "điều khoản 7.2", "hồ sơ"];
const act = {
  async list(u, k, c) { const r = await call(u, "ds câu hỏi", "GET", `/api/communities/${c}/questions`); r?.items?.slice(0, 5).forEach((q) => k.q.includes(q.id) || remember(k.q, q.id)); },
  async question(u, k) { if (k.q.length) { const q = pick(k.q); await call(u, "xem câu hỏi", "GET", `/api/questions/${q}`); await call(u, "xem trả lời", "GET", `/api/questions/${q}/answers`); } },
  async topics(u, k, c) { await call(u, "ds diễn đàn", "GET", `/api/communities/${c}/topics`); },
  async search(u, k, c) { await call(u, "tìm kiếm", "GET", `/api/search?q=${encodeURIComponent(pick(WORDS))}&c=${c}`); },
  async home(u) { await call(u, "bảng tin", "GET", "/api/feed"); await call(u, "số thông báo", "GET", "/api/notifications/unread-count"); },
  async history(u) { const t = `00000000-0000-4001-8000-${z(Math.floor(u / PER) * 100 + rnd(10))}`; await call(u, "lịch sử chat", "GET", `/api/chat-topics/${t}/messages`); },
  async ask(u, k, c) { const q = await call(u, "đăng câu hỏi", "POST", `/api/communities/${c}/questions`, { title: `Câu hỏi chạy bền ${crypto.randomUUID()}`, body_md: "Nhờ mọi người **xem giúp** phần đánh giá rủi ro.", tags: [] }); remember(k.q, q?.id); },
  async answer(u, k) { if (k.q.length) await call(u, "đăng trả lời", "POST", `/api/questions/${pick(k.q)}/answers`, { body_md: `Theo tôi nên xem điều khoản 7.2. ${crypto.randomUUID()}` }); },
  async vote(u, k) { if (k.q.length) await call(u, "vote", "PUT", `/api/questions/${pick(k.q)}/vote`, { value: rnd(2) }); },
  async file(u, k, c) { // nửa gắn vào câu hỏi rồi tải về, một phần tư xóa, một phần tư bỏ quên
    const [name, bytes] = pick(rnd(10) ? small : big);
    const a = await call(u, bytes.length < 1e6 ? "tải lên nhỏ" : "tải lên lớn", "POST", `/api/communities/${c}/attachments?name=${name}`, null, bytes);
    if (!a) return;
    const w = rnd(4);
    if (w < 2) { const q = await call(u, "đăng câu hỏi", "POST", `/api/communities/${c}/questions`, { title: `Câu hỏi có tệp ${crypto.randomUUID()}`, body_md: `Xem ảnh\n\n![a](attachment:${a.id})`, tags: [] }); remember(k.q, q?.id); await call(u, "tải về", "GET", `/api/attachments/${a.id}`); }
    else if (w === 2) await call(u, "xóa tệp", "DELETE", `/api/attachments/${a.id}`);
  },
};
const MIX = { list: 20, question: 20, topics: 8, search: 10, home: 18, history: 12, ask: 2, answer: 4, vote: 5, file: 1 };
const bag = Object.entries(MIX).flatMap(([k, n]) => Array(n).fill(k));

const sql = (q) => execFileSync("psql", ["-h", "127.0.0.1", "-p", "55432", "-U", "postgres", "-d", "bench_ws", "-AtF,", "-c", q]).toString().trim();
const status = () => Object.fromEntries(readFileSync(`/proc/${pid}/status`, "utf8").split("\n").map((l) => l.split(/:\s+/)));
const cpu = () => { const f = readFileSync(`/proc/${pid}/stat`, "utf8").split(") ")[1].split(" "); return (+f[11] + +f[12]) / 100; };
const p = (a, q) => (a.length ? +a[Math.floor((a.length - 1) * q)].toFixed(1) : null);
writeFileSync(out, "");
const t0 = Date.now(); let lastCpu = cpu(), lastT = t0;
const sample = () => {
  const s = status(), now = Date.now(), c = cpu();
  const by = {}; for (const [n, v] of lat) (by[n] ??= []).push(v);
  const all = lat.map((x) => x[1]).sort((a, b) => a - b); lat = [];
  const [conns, active, size, outbox] = sql("SELECT (SELECT count(*) FROM pg_stat_activity WHERE datname='bench_ws' AND usename LIKE 'community%'), (SELECT count(*) FROM pg_stat_activity WHERE datname='bench_ws' AND state='idle in transaction'), pg_database_size('bench_ws')/1048576, (SELECT count(*) FROM outbox WHERE processed_at IS NULL)").split(",").map(Number);
  appendFileSync(out, JSON.stringify({ t: Math.round((now - t0) / 1000), rss: Math.round(parseInt(s.VmRSS) / 1024), threads: +s.Threads, fd: readdirSync(`/proc/${pid}/fd`).length,
    cpu: +((c - lastCpu) / ((now - lastT) / 1000)).toFixed(2), pg: conns, idle_tx: active, db_mb: size, outbox, n: all.length, inflight, p50: p(all, .5), p95: p(all, .95), p99: p(all, .99),
    by: Object.fromEntries(Object.entries(by).map(([k, v]) => [k, [v.length, p(v.sort((a, b) => a - b), .95)]])), codes }) + "\n");
  codes = {}; lastCpu = c; lastT = now;
};
const timer = setInterval(sample, 10000);
for (let i = 0; Date.now() - t0 < secs * 1000; i++) { // vòng mở: không chờ phản hồi
  const wait = t0 + (i * 1000) / rps - Date.now(); if (wait > 0) await new Promise((r) => setTimeout(r, wait));
  const u = rnd(USERS); inflight++; void act[pick(bag)](u, known[Math.floor(u / PER)], community(u)).finally(() => inflight--);
}
clearInterval(timer); await new Promise((r) => setTimeout(r, 3000)); sample();
console.log("tổng", total); process.exit(0);
