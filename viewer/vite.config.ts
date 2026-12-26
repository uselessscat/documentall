import tailwindcss from "@tailwindcss/vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

// One build is committed to `dist` and embedded in the binary: the HTML, JS
// and CSS served by `dall view` and copied into the folder of `export --html`.
// A classic script (not a module) can also be loaded from `file://`.
export default defineConfig({
  plugins: [
    tailwindcss(),
    {
      // Both the server and file export prohibit inline style attributes.
      name: "command-item-csp",
      enforce: "pre",
      transform(code, id) {
        if (id.endsWith("/bits-ui/dist/bits/command/components/command-item.svelte")) {
          return code.replace('style="display: contents;"', 'class="contents"');
        }
      },
    },
    svelte(),
  ],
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
  test: {
    include: ["tests/unit/**/*.test.ts"],
    coverage: {
      provider: "v8",
      // The logic without a browser. Components are covered by `tests/e2e`,
      // which drives the build and is not measured.
      include: ["src/lib/**/*.ts"],
      reporter: ["text-summary", ["lcovonly", { file: "viewer.info", projectRoot: ".." }]],
      reportsDirectory: "../target/reports/viewer-coverage",
    },
  },
});
