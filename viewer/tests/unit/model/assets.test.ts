import { describe, expect, it } from "vitest";
import { indexAssets, normalizeAssetPath, relativeTarget } from "../../../src/lib/model/assets";

describe("assets", () => {
  it("normalizes paths inside the project and rejects what leaves it", () => {
    expect(normalizeAssetPath("./folder/../a.txt")).toBe("a.txt");
    expect(normalizeAssetPath("folder//a.txt")).toBe("folder/a.txt");
    expect(normalizeAssetPath("../a.txt")).toBeUndefined();
    expect(normalizeAssetPath("a\\b.txt")).toBeUndefined();
  });

  it("resolves relative Markdown targets from the file of the node", () => {
    expect(relativeTarget("docs/page.dall", "_assets/pic.svg")).toEqual({
      path: "docs/_assets/pic.svg",
      suffix: "",
    });
    expect(relativeTarget("docs/page.dall", "./a.txt#part")).toEqual({
      path: "docs/a.txt",
      suffix: "#part",
    });
    expect(relativeTarget("page.dall", "../a.txt")).toBeUndefined();
    for (const target of ["https://x.test/a", "mailto:a@b.c", "/abs", "#part", "//host/a"]) {
      expect(relativeTarget("docs/page.dall", target)).toBeUndefined();
    }
  });

  it("indexes assets by normalized path", () => {
    const asset = { field: "file", path: "docs/./a.txt", url: "asset/docs/a.txt", media_type: "text/plain", bytes: 1 };
    expect(indexAssets([{ assets: [asset] }]).get("docs/a.txt")).toBe(asset);
  });
});
