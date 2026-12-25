// Project paths of assets and relative Markdown targets, always from the root.

import type { Asset } from "./types";

/** A project path without `.` or `..`, or undefined when it leaves the root. */
export function normalizeAssetPath(raw: string): string | undefined {
  if (raw.includes("\\")) return undefined;
  const parts: string[] = [];
  for (const part of raw.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") {
      if (parts.length === 0) return undefined;
      parts.pop();
    } else {
      parts.push(part);
    }
  }
  return parts.length > 0 ? parts.join("/") : undefined;
}

export interface RelativeTarget {
  /** Project path, from the folder of the node's file. */
  path: string;
  /** `?query` or `#fragment`, kept when the asset is linked. */
  suffix: string;
}

/** Project path named by a relative Markdown link or image, if it is one. */
export function relativeTarget(file: string, href: string): RelativeTarget | undefined {
  const raw = href.trim();
  if (
    raw === "" ||
    raw.startsWith("/") ||
    raw.startsWith("\\") ||
    raw.startsWith("#") ||
    raw.startsWith("?") ||
    raw.startsWith("//") ||
    /^[A-Za-z][A-Za-z0-9+.-]*:/.test(raw)
  ) {
    return undefined;
  }
  const cut = raw.search(/[?#]/);
  const suffix = cut >= 0 ? raw.slice(cut) : "";
  const pathPart = cut >= 0 ? raw.slice(0, cut) : raw;
  if (pathPart === "") return undefined;
  let decoded: string;
  try {
    decoded = decodeURIComponent(pathPart);
  } catch {
    return undefined;
  }
  if (decoded.includes("\\") || decoded.startsWith("/")) return undefined;
  const joined = [...file.split("/").slice(0, -1), ...decoded.split("/")].join("/");
  const path = normalizeAssetPath(joined);
  return path ? { path, suffix } : undefined;
}

/** Every asset of the model by its project path, the first one deciding. */
export function indexAssets(nodes: readonly { assets: readonly Asset[] }[]): Map<string, Asset> {
  const index = new Map<string, Asset>();
  for (const node of nodes) {
    for (const asset of node.assets) {
      const path = normalizeAssetPath(asset.path);
      if (path && !index.has(path)) index.set(path, asset);
    }
  }
  return index;
}
