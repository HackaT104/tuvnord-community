import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

// Đăng nhập thật: trình duyệt → Community → trang LMS giả → Community đọc mã và hồ sơ từ database LMS → phiên.
const env = { PGHOST: "127.0.0.1", PGPORT: "55432", ...process.env };
const psql = (db: string, q: string) => execFileSync("psql", ["-U", "postgres", "-d", db, "-Atqc", q], { env }).toString().trim();
const sql = (q: string) => psql("e2e_real", q);
const lms = (q: string) => psql("e2e_lms", q);
const password = (name: string) => readFileSync("/tmp/e2e_lms_accounts.tsv", "utf8").split("\n").find((l) => l.startsWith(`${name}\t`))!.split("\t")[1]!;
const lmsBreak = () => lms("REVOKE USAGE ON SCHEMA community_export FROM community_reader");
const lmsFix = () => lms("GRANT USAGE ON SCHEMA community_export TO community_reader");
const metric = async (name: string) => Number((await (await fetch("http://127.0.0.1:8092/metrics")).text()).match(new RegExp(`^${name} (.+)$`, "m"))?.[1]);

async function login(page: Page, name: string, pw = password(name)) {
  await page.goto("/");
  await page.getByRole("link", { name: /Đăng nhập/ }).first().click();
  await page.getByLabel("Tên tài khoản thử").fill(name);
  await page.getByLabel("Mật khẩu thử").fill(pw);
  await page.getByRole("button", { name: "Đăng nhập" }).click();
}

test.afterEach(() => { lmsFix(); });

test("đăng nhập qua LMS, thấy khóa học của mình; khởi động lại API lúc LMS sống hay chết đều không khóa ai", async ({ page }) => {
  await login(page, "hocvien1", "sai-mat-khau");
  await expect(page.getByRole("alert")).toContainText("Sai tên tài khoản");
  await login(page, "hocvien1");
  await expect(page).toHaveURL("http://127.0.0.1:4174/");
  await expect(page.getByText("ISO 27001 – Đánh giá viên nội bộ").first()).toBeVisible();
  const session = (await page.context().cookies()).find((c) => c.name === "__Host-community_session")!;
  expect(session).toMatchObject({ httpOnly: true, secure: true, sameSite: "Lax" });

  const id = lms("SELECT id FROM fake_lms.accounts WHERE login='hocvien1'");
  const status = () => sql(`SELECT status FROM users WHERE lms_user_id='${id}'`);
  // Chỉ làm người này quá hạn đồng bộ: người dùng có sẵn trong seed.sql không tồn tại ở LMS giả.
  const age = () => sql(`UPDATE users SET last_sync_at = now() - interval '1 hour', last_sync_attempt_at = now() - interval '1 hour' WHERE lms_user_id='${id}'`);
  const synced = () => sql(`SELECT last_sync_at > now() - interval '1 minute' FROM users WHERE lms_user_id='${id}'`);

  age();
  execFileSync("./e2e-real/stack.sh", ["restart-api"], { stdio: "inherit" });
  await expect.poll(synced).toBe("t");
  expect(status()).toBe("active");
  expect(await metric("community_lms_sync_last_ok_timestamp_seconds")).toBeGreaterThan(0);

  lmsBreak();
  age();
  execFileSync("./e2e-real/stack.sh", ["restart-api"], { stdio: "inherit" });
  await expect.poll(() => metric("community_lms_sync_failed")).toBe(1);
  expect(status()).toBe("active");
  expect((await page.request.get("/api/me")).status()).toBe(200);
});

test("LMS hỏng lúc đăng nhập: báo lỗi tạm thời, không tạo phiên", async ({ page }) => {
  lmsBreak();
  const back = page.waitForResponse((r) => r.url().includes("/auth/callback"));
  await login(page, "hocvien2");
  expect((await back).status()).toBe(503);
  expect((await page.context().cookies()).some((c) => c.name === "__Host-community_session")).toBe(false);
});

test("tài khoản đã bị khóa ở LMS thì không đăng nhập được", async ({ page }) => {
  lms("UPDATE fake_lms.accounts SET is_active=false WHERE login='hocvien2'");
  const back = page.waitForResponse((r) => r.url().includes("/auth/callback"));
  await login(page, "hocvien2");
  expect((await back).status()).toBe(401);
});
