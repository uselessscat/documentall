<script lang="ts">
  import type { Box } from "../../lib/exploration/boxes";
  import type { BoxActions } from "../../lib/exploration/workspace";
  import type { Rect } from "../../lib/canvas/geometry";
  import { BOX_WIDTH, GAP_X, treeLayout } from "../../lib/exploration/tree-layout";
  import ActionBox from "./ActionBox.svelte";
  import BranchEdge from "./BranchEdge.svelte";
  import Canvas, { type Edge, type Item, type Size } from "./Canvas.svelte";
  import NodeBox from "./NodeBox.svelte";

  let {
    boxes,
    reveal,
    visits,
    pin,
    start,
    actions,
    resizing,
    onrearrange,
    label,
  }: {
    boxes: Box[];
    reveal: string | null;
    visits: number;
    pin: { id: string } | null;
    start: string;
    actions: BoxActions;
    /** A card is being resized: the others follow at once. */
    resizing: boolean;
    onrearrange: () => void;
    label: string;
  } = $props();

  let canvas: Canvas;
  let sizes = $state.raw<ReadonlyMap<string, Size>>(new Map());
  const edgeTypes = { branch: BranchEdge };
  const nodeTypes = { element: NodeBox, action: ActionBox };

  const places = $derived(treeLayout(boxes, sizes));
  const items = $derived(
    boxes.map((box): Item => {
      const { x = 0, y = 0 } = places.get(box.key) ?? {};
      return { id: box.key, type: box.type, position: { x, y }, data: { box, actions } };
    }),
  );
  const edges = $derived(
    boxes.flatMap((box): Edge[] =>
      box.parent ? [{ id: box.key, source: box.parent, target: box.key, type: "branch" }] : [],
    ),
  );
  const byKey = $derived(new Map(boxes.map((box) => [box.key, box])));

  /** Bounds of the tree with the given sizes, for Fit View to find the zoom. */
  function layoutBounds(sizes: ReadonlyMap<string, Size>): Rect | null {
    const places = treeLayout(boxes, sizes);
    if (places.size === 0) return null;
    let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
    for (const { x, y, width, height } of places.values()) {
      left = Math.min(left, x);
      top = Math.min(top, y);
      right = Math.max(right, x + width);
      bottom = Math.max(bottom, y + height);
    }
    return { x: left, y: top, width: right - left, height: bottom - top };
  }

  export function reset() {
    canvas.reset();
  }
</script>

<Canvas
  bind:this={canvas}
  bind:sizes
  {items}
  {edges}
  {nodeTypes}
  {edgeTypes}
  {label}
  follow={reveal === null
    ? null
    : {
        id: reveal,
        mode: "show",
        visit: visits,
        beside: boxes.some((box) => box.parent === reveal) ? GAP_X + BOX_WIDTH : 0,
      }}
  {pin}
  {start}
  {layoutBounds}
  instant={resizing}
  onrearrange={() => {
    onrearrange();
    canvas.reset();
  }}
  onremove={(key) => {
    const box = byKey.get(key);
    if (box?.type === "element") actions.close(box.id);
  }}
/>
