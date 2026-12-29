import { defineConfig } from "eslint/config";
import tailwindcss from "eslint-plugin-tailwindcss";
import svelteParser from "svelte-eslint-parser";
import tseslint from "typescript-eslint";

const tailwind = tailwindcss.configs.recommended;

// Classes defined by the viewer's own stylesheet and by Svelte Flow. Everything
// else must be a Tailwind utility, so a mistyped class is still caught.
const projectClasses = [
  "badge",
  "bar",
  "body",
  "bottom",
  "box",
  "boxes",
  "card",
  "code-block",
  "corner",
  "editor",
  "elsewhere",
  "face",
  "fields",
  "full",
  "graph",
  "graph-controls",
  "graph-dots",
  "graph-names",
  "graph-stage",
  "heading",
  "icon",
  "id",
  "kind",
  "mark",
  "listing",
  "map",
  "matrix",
  "mini",
  "nopan",
  "nowheel",
  "open",
  "path",
  "primary",
  "prose",
  "quiet",
  "reader",
  "ref",
  "relation-group",
  "resize",
  "right",
  "row",
  "side",
  "stage",
  "table-scroll",
  "visit",
  "svelte-flow__.*",
];

const shared = {
  ...tailwind,
  settings: {
    tailwindcss: {
      cssConfigPath: "./src/app.css",
    },
  },
  rules: {
    ...tailwind.rules,
    // Prefer canonical utilities, e.g. `aria-current` instead of `aria-[current=true]`.
    "tailwindcss/enforces-canonical-classname": "warn",
    // Prettier owns class order through prettier-plugin-tailwindcss.
    "tailwindcss/classnames-order": "off",
    "tailwindcss/no-custom-classname": ["warn", { whitelist: projectClasses }],
  },
};

export default defineConfig([
  {
    ignores: ["dist/**", "node_modules/**", "playwright-report/**", "test-results/**"],
  },
  {
    ...shared,
    files: ["src/**/*.svelte"],
    languageOptions: {
      parser: svelteParser,
      parserOptions: {
        parser: tseslint.parser,
        extraFileExtensions: [".svelte"],
      },
    },
  },
  {
    ...shared,
    files: ["src/**/*.ts"],
    languageOptions: {
      parser: tseslint.parser,
    },
  },
]);
