import { defineConfig } from "@playwright/test";

const database = process.env.SPECTER_E2E_DATABASE_URL;
if (!database || !["127.0.0.1", "localhost"].includes(new URL(database).hostname)) {
  throw new Error("Set SPECTER_E2E_DATABASE_URL to a migrated, disposable local test database.");
}

const baseURL = "http://127.0.0.1:3101";
// Migrations are applied by the Rust suite. Never inherit an unrelated admin URL.
delete process.env.DATABASE_ADMIN_URL;

export default defineConfig({
  testDir: "./e2e",
  use: { baseURL, browserName: "chromium" },
  webServer: [
    {
      command: "cargo run --locked --bin specter -- serve --host 127.0.0.1 --port 8080",
      url: "http://127.0.0.1:8080/api/v1/health",
      timeout: 120_000,
      env: {
        DATABASE_URL: database,
        SPECTER_CORS_ORIGINS: baseURL,
        SPECTER_PERSONAL_MODE: "true",
        SPECTER_LLM_PROVIDER: "mock",
      },
    },
    {
      command: "node node_modules/next/dist/bin/next start apps/web -H 127.0.0.1 -p 3101",
      url: baseURL,
    },
  ],
});
