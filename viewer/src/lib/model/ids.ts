// How everything that can be opened is named, and the layer each name belongs to.

export const LAYERS = ["types", "nodes", "folders"] as const;
export type Layer = (typeof LAYERS)[number];

/** Kinds of the elements of the last layer, next to the ones of the profile. */
export const FOLDER = "folder";
export const FILE = "file";

// Node IDs have neither colons nor slashes, so these never clash with them.
export const typeId = (kind: string): string => `t:${kind}`;
/** Folders and files alike. */
export const pathId = (path: string): string => `f:${encodeURIComponent(path)}`;
export const kindOf = (id: string): string => id.slice(2);
export const pathOf = (id: string): string => decodeURIComponent(id.slice(2));
export function layerOf(id: string): Layer {
  return id.startsWith("t:") ? "types" : id.startsWith("f:") ? "folders" : "nodes";
}

/** Order of the cards in the views: folders first, then types, then instances. */
export function cardRank(id: string): number {
  const layer = layerOf(id);
  return layer === "folders" ? 0 : layer === "types" ? 1 : 2;
}

export const folderOf = (file: string): string => file.split("/").slice(0, -1).join("/");
