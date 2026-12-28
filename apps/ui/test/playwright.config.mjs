import { defineConfig, devices } from '@playwright/test'

// Each worker starts its own mock server (ui.spec.mjs), so tests run in parallel without sharing state.
export default defineConfig({
  testDir: '.',
  testMatch: /\.spec\.mjs$/,
  outputDir: '../../../output/ui-test/results',
  fullyParallel: true,
  workers: process.env.CI ? 2 : undefined,
  timeout: 15000,
  expect: { timeout: 4000 },
  reporter: [['list']],
  use: { trace: 'retain-on-failure' },
  // Tests tagged @touch also run on a touch phone in WebKit, the engine of every iOS browser.
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 1280, height: 800 } } },
    { name: 'iphone', grep: /@touch/, use: { ...devices['iPhone 13'] } },
  ],
})
