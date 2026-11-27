import { defineConfig } from '@playwright/test';

const baseURL = process.env.CSH_WEB_BASE_URL;
if (!baseURL) throw new Error('Set CSH_WEB_BASE_URL to a disposable local-persona stack.');

export default defineConfig({
  testDir: './specs',
  reporter: 'list',
  workers: 1,
  use: {
    baseURL,
    browserName: 'chromium',
    launchOptions: process.env.CSH_CHROMIUM_PATH
      ? { executablePath: process.env.CSH_CHROMIUM_PATH }
      : {},
  },
});
