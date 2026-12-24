import { svelte } from "@sveltejs/vite-plugin-svelte";
import { viteSingleFile } from "vite-plugin-singlefile";
import { defineConfig } from "vitest/config";

// Two outputs share one source tree and are both committed to `dist`:
// - default: index.html + app.js + app.css, served by `dall view`;
// - offline: one self-contained offline.html, the template of `export --html`.
export default defineConfig(({ mode }) => {
  const offline = mode === "offline";
  return {
    plugins: [svelte(), ...(offline ? [viteSingleFile()] : [])],
    base: "./",
    build: {
      outDir: "dist",
      emptyOutDir: !offline,
      target: "es2022",
      chunkSizeWarningLimit: 1500,
      rollupOptions: {
        input: offline ? "offline.html" : "index.html",
        output: {
          entryFileNames: "app.js",
          assetFileNames: "app[extname]",
        },
      },
    },
    test: { include: ["tests/unit/**/*.test.ts"] },
  };
});
