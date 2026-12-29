import type { Following, Size } from "../canvas/geometry";
import type { Selection } from "../model/graph";
import type { ActionBoxData } from "./boxes";
import type { BoxKey } from "./explorer";

/** Most that a graph draws: more than this is a stain, however fast it is. */
export const MAX_NODES = 5000;
export const MAX_EDGES = 20000;

/** What can be done from a box; the graph offers opening and closing too. */
export interface BoxActions {
  open: (id: string, key: BoxKey) => void;
  close: (id: string) => void;
  fold: (id: string) => void;
  /** Press a button box: list more or show the closed elements. */
  press: (button: ActionBoxData) => void;
  /** Bring one closed element back, without restoring the rest. */
  restore: (id: string) => void;
  /** `null` returns to the automatic size. `done` is false while dragging. */
  resize: (id: string, size: Size | null, done: boolean) => void;
}

/** What is seen in full while the rest is dimmed. */
export interface Highlight {
  nodes: ReadonlySet<string>;
  edges: ReadonlySet<string>;
  /** It is a path: its lines are thicker. */
  path?: boolean;
}

/** What the graph side shows. */
export interface GraphView {
  label: string;
  selection: Selection;
  /** Node drawn larger, usually the one being read. */
  focus?: string | null;
  /** What visiting a node does to the camera; `fit` shows all its links. */
  following: Following;
  /** Fading level of each node; without one it is seen in full. */
  fade?: ReadonlyMap<string, number>;
  /** When set, everything outside it is dimmed. */
  highlight?: Highlight | null;
  /** Nodes that keep their label however far the graph is seen from. */
  named?: ReadonlySet<string>;
  onopen: (id: string) => void;
  onremove: (id: string) => void;
}
