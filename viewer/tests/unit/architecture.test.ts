import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const LIB = fileURLToPath(new URL("../../src/lib", import.meta.url));

/** What each folder of `src/lib` may import from, besides itself. */
const MAY_IMPORT: Record<string, readonly string[]> = {
  // The core: what an export says. Nothing about screens, servers or state.
  model: [],
  canvas: [],
  navigation: [],
  presentation: ["model"],
  search: ["model"],
  exploration: ["model", "canvas"],
  session: ["model", "search", "presentation"],
  editing: ["model", "session"],
  // Implements the ports that `session` and `editing` declare.
  server: ["model", "session", "editing"],
};
/** The composition root: the only one that may import from every folder. */
const ROOT = "app.svelte.ts";

const files = readdirSync(LIB, { recursive: true, encoding: "utf8" })
  .map((file) => file.replaceAll("\\", "/"))
  .filter((file) => file.endsWith(".ts"));
/** File -> files of the project it imports, by their path from `src/lib`. */
const imports = new Map(
  files.map((file) => {
    const text = readFileSync(join(LIB, file), "utf8");
    const found = [...text.matchAll(/(?:from|import)\s*\(?\s*"(\.[^"]+)"/g)].map(
      ([, path = ""]) => `${relative(LIB, resolve(LIB, dirname(file), path)).replaceAll("\\", "/")}.ts`,
    );
    return [file, found] as const;
  }),
);
const folderOf = (file: string) => file.split("/")[0] ?? "";

describe("architecture of src/lib", () => {
  it("has a rule for every folder", () => {
    const folders = new Set(files.filter((file) => file !== ROOT).map(folderOf));
    expect([...folders].sort()).toEqual(Object.keys(MAY_IMPORT).sort());
  });

  it("only imports files of src/lib", () => {
    const unknown = [...imports].flatMap(([file, found]) =>
      found.filter((other) => !imports.has(other)).map((other) => `${file} -> ${other}`),
    );
    expect(unknown).toEqual([]);
  });

  it("only depends in the allowed direction", () => {
    const wrong = [...imports].flatMap(([file, found]) =>
      file === ROOT
        ? []
        : found
            .filter(
              (other) => folderOf(other) !== folderOf(file) && !MAY_IMPORT[folderOf(file)]?.includes(folderOf(other)),
            )
            .map((other) => `${file} -> ${other}`),
    );
    expect(wrong).toEqual([]);
  });

  it("has no import cycles, not even of types", () => {
    const cycles: string[] = [];
    const done = new Set<string>();
    const walk = (file: string, path: readonly string[]): void => {
      if (path.includes(file)) cycles.push([...path.slice(path.indexOf(file)), file].join(" -> "));
      if (done.has(file) || path.includes(file)) return;
      for (const other of imports.get(file) ?? []) walk(other, [...path, file]);
      done.add(file);
    };
    for (const file of files) walk(file, []);
    expect(cycles).toEqual([]);
  });
});
