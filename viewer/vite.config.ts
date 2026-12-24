import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

// One build is committed to `dist` and embedded in the binary: the HTML, JS
// and CSS served by `dall view` and copied into the folder of `export --html`.
// A classic script (not a module) can also be loaded from `file://`.
export default defineConfig({
  plugins: [svelte()],
  base: "./",
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "es2022",
    chunkSizeWarningLimit: 1500,
    rollupOptions: {
      input: "index.html",
      output: {
        entryFileNames: "app.js",
        assetFileNames: "app[extname]",
      },
    },
  },
  test: { include: ["tests/unit/**/*.test.ts"] },
});
