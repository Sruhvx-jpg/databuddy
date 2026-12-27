import fs from "node:fs";
import { defineConfig } from "@playwright/test";
import { E2E_WEB_URL } from "./helpers/env.js";

function resolveChromiumExecutable(): string | undefined {
  const fromEnv = process.env["PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH"];
  if (fromEnv !== undefined && fromEnv.trim().length > 0) {
    return fromEnv.trim();
  }
  if (
    process.env["CI"] === undefined &&
    fs.existsSync("/usr/bin/google-chrome")
  ) {
    return "/usr/bin/google-chrome";
  }
  return undefined;
}

const executablePath = resolveChromiumExecutable();

export default defineConfig({
  testDir: "./specs",
  fullyParallel: false,
  workers: 1,
  retries: process.env["CI"] !== undefined ? 1 : 0,
  timeout: 60_000,
  expect: {
    timeout: 15_000,
  },
  reporter: process.env["CI"] !== undefined ? [["github"], ["list"]] : "list",
  globalSetup: "./helpers/global-setup.ts",
  use: {
    baseURL: E2E_WEB_URL,
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
    viewport: { width: 1280, height: 800 },
  },
  projects: [
    {
      name: "chromium",
      use: {
        browserName: "chromium",
        launchOptions: executablePath !== undefined ? { executablePath } : {},
      },
    },
  ],
});
