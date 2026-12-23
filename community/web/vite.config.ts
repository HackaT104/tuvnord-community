/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

/** Giống hệt CSP dự kiến ở Caddy (docs/ARCHITECTURE.md §8): e2e chạy dưới đúng chính sách này. */
const CSP = "default-src 'self'; script-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": new URL("./src", import.meta.url).pathname } },
  server: {
    // Dev: API cùng origin qua proxy (production: Caddy).
    proxy: { "/api": "http://127.0.0.1:8090", "/auth": "http://127.0.0.1:8090", "/ws": { target: "ws://127.0.0.1:8090", ws: true } },
  },
  // e2e thật: `vite preview` cũng proxy /api tới API (production: Caddy).
  preview: { headers: { "Content-Security-Policy": CSP }, proxy: { "/api": "http://127.0.0.1:8090", "/auth": "http://127.0.0.1:8090", "/ws": { target: "ws://127.0.0.1:8090", ws: true } } },
  test: { globals: true, environment: "jsdom", setupFiles: ["./src/test-setup.ts"], include: ["src/**/*.test.{ts,tsx}"] },
});
