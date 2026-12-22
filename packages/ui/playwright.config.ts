import { defineConfig, devices } from "@playwright/test";

// Looks at the built catalogue. Text is drawn differently by each system: only the Linux
// pictures of the CI are committed.
export default defineConfig({
  testDir: "visual",
  snapshotPathTemplate: "visual/baseline/{platform}/{arg}{ext}",
  fullyParallel: true,
  reporter: "list",
  use: { ...devices["Desktop Chrome"], baseURL: "http://127.0.0.1:4174" },
  expect: { toHaveScreenshot: { animations: "disabled" } },
  webServer: {
    command: "vite preview --port 4174 --strictPort --host 127.0.0.1",
    url: "http://127.0.0.1:4174",
    reuseExistingServer: false,
  },
});
