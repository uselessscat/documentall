import { defineConfig } from "@playwright/test";

// Drives the real binary (`cargo build` first) against temporary copies of
// the examples, so it covers the embedded build, the server and the engine.
export default defineConfig({
  testDir: "tests/e2e",
  // Each test has its own project copy and server port.
  fullyParallel: true,
  workers: 4,
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: {
    viewport: { width: 1400, height: 950 },
    // Software WebGL, for machines without a GPU.
    launchOptions: { args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] },
  },
});
