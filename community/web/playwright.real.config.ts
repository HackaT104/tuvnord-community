import { defineConfig } from "@playwright/test";

// e2e THẬT: trình duyệt → vite preview (proxy /api) → community-api (binary thật) → PostgreSQL thật. Dữ liệu giả.
export default defineConfig({
  testDir: "./e2e-real",
  workers: 1, // chung một DB
  fullyParallel: false,
  globalSetup: "./e2e-real/global-setup.ts",
  use: {
    baseURL: "http://127.0.0.1:4174",
    // LC_ALL: thiếu locale UTF-8 thì Chromium đổi tên tệp tải về có dấu thành "download".
    launchOptions: { env: { ...(process.env as Record<string, string>), LC_ALL: "C.UTF-8" }, ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {}) },
  },
  webServer: { command: "npm run build && npx vite preview --host 127.0.0.1 --port 4174 --strictPort", url: "http://127.0.0.1:4174", reuseExistingServer: false, timeout: 120_000 },
});
