<script module lang="ts">
  import type { Edge, Node } from "@xyflow/svelte";
  import type { Point, Size } from "../lib/canvas/geometry";

  /** A node where it should end up; `from` is where a new one appears. */
  export type Item = Node & { from?: Point | undefined };
  export type { Edge, Point, Size };
</script>

<script lang="ts">
  // The canvas behind both sides of a workspace: same gestures, same controls,
  // same movement. What is drawn on it is up to the caller.
  import { SvelteFlow, type EdgeTypes, type NodeTypes } from "@xyflow/svelte";
  import { cubicInOut } from "svelte/easing";
  import { prefersReducedMotion } from "svelte/motion";
  import { untrack } from "svelte";
  import { app } from "../lib/app.svelte";
  import Camera from "./Camera.svelte";

  let {
    items,
    edges,
    nodeTypes,
    edgeTypes = {},
    label,
    reveal = null,
    sizes = $bindable(new Map()),
    visits = 0,
    pin = null,
    beside = 0,
    start = "",
    instant = false,
    draggable = false,
    onopen,
    onremove,
    onedge,
    onplace,
    onrearrange,
  }: {
    items: Item[];
    edges: Edge[];
    nodeTypes: NodeTypes;
    edgeTypes?: EdgeTypes;
    label: string;
    /** Node to keep in view. Without it, everything is kept in view. */
    reveal?: string | null;
    /** A change asks to see the revealed node again. */
    visits?: number;
    /** Room to show next to the revealed node, when both fit. */
    beside?: number;
    /** Bring this node to the top once: the list continues after it. */
    pin?: { id: string } | null;
    /** A change goes back to the beginning, where the new content is. */
    start?: string;
    /** Move without transition, following the pointer. */
    instant?: boolean;
    /** Measured size of each node. */
    sizes?: ReadonlyMap<string, Size>;
    draggable?: boolean;
    onopen?: (id: string) => void;
    /** Right button on a node. */
    onremove?: (id: string) => void;
    onedge?: (id: string) => void;
    /** A node was dropped somewhere else. */
    onplace?: (id: string, position: Point) => void;
    onrearrange: () => void;
  } = $props();

  const DURATION = 550;
  const MARGIN = 12;
  const duration = () => (prefersReducedMotion.current ? 0 : DURATION);

  let pane: HTMLElement;
  let camera: Camera;
  let ready = $state(false);
  let zoom = $state(1);
  let nodes = $state.raw<Node[]>([]);
  let lines = $state.raw<Edge[]>([]);
  let frame = 0;
  /** The person moved the canvas since the last automatic framing. */
  let moved = false;

  /** Everything travels together from where it is now to its new place. */
  function travel(targets: Item[]) {
    cancelAnimationFrame(frame);
    const now = new Map(nodes.map((node) => [node.id, node.position]));
    const starts = targets.map((item) => now.get(item.id) ?? item.from ?? item.position);
    const still = targets.every(
      ({ position }, index) =>
        Math.hypot(position.x - (starts[index]?.x ?? 0), position.y - (starts[index]?.y ?? 0)) < 0.5,
    );
    const total = still || instant ? 0 : duration();
    let elapsed = 0;
    let last = performance.now();
    const step = (time: number) => {
      // A slow frame delays the movement instead of skipping part of it.
      elapsed += Math.min(40, Math.max(0, time - last));
      last = time;
      const progress = total === 0 ? 1 : Math.min(1, elapsed / total);
      const eased = cubicInOut(progress);
      const known = new Map(nodes.map((node) => [node.id, node]));
      nodes = targets.map(({ from: _from, ...item }, index) => {
        const start = starts[index] ?? item.position;
        const position = {
          x: start.x + (item.position.x - start.x) * eased,
          y: start.y + (item.position.y - start.y) * eased,
        };
        const measured = known.get(item.id)?.measured;
        return measured ? { ...item, position, measured } : { ...item, position };
      });
      if (progress < 1) frame = requestAnimationFrame(step);
    };
    step(last);
  }

  function rectOf(item: Item) {
    const size = sizes.get(item.id) ?? { width: item.initialWidth ?? 0, height: item.initialHeight ?? 0 };
    const [ox, oy] = item.origin ?? [0, 0];
    return { x: item.position.x - ox * size.width, y: item.position.y - oy * size.height, ...size };
  }

  function frameAll(time: number) {
    if (items.length === 0) return;
    const rects = items.map(rectOf);
    const x = Math.min(...rects.map((rect) => rect.x));
    const y = Math.min(...rects.map((rect) => rect.y));
    const width = Math.max(...rects.map((rect) => rect.x + rect.width)) - x;
    const height = Math.max(...rects.map((rect) => rect.y + rect.height)) - y;
    // Labels reach further than the symbols they belong to.
    camera.fit({ x: x - 40, y, width: width + 80, height: height + 16 }, { width: pane.clientWidth, height: pane.clientHeight }, time);
    moved = false;
  }

  function show(id: string) {
    const item = items.find((other) => other.id === id);
    if (item) {
      const area = { width: pane.clientWidth, height: pane.clientHeight };
      const rect = rectOf(item);
      const extra = id === reveal && (rect.width + beside) * zoom <= area.width - 2 * MARGIN ? beside : 0;
      camera.show({ ...rect, width: rect.width + extra }, area, MARGIN, duration());
    }
  }

  // Momentum: after a quick drag the canvas keeps going and slows down.
  const GLIDE = 1000;
  let trail: { time: number; x: number; y: number }[] = [];
  function glide() {
    const now = performance.now();
    const recent = trail.filter((point) => now - point.time < 100);
    trail = [];
    const [first, last] = [recent[0], recent.at(-1)];
    if (!first || !last || now - last.time > 50 || last.time - first.time < 8) return;
    const elapsed = last.time - first.time;
    // `cubicOut` starts at three times its mean speed: this one continues.
    const reach = (from: number, to: number) => (((to - from) / elapsed) * GLIDE) / 3;
    const [dx, dy] = [reach(first.x, last.x), reach(first.y, last.y)];
    if (Math.hypot(dx, dy) > 30) camera.glide(dx, dy, prefersReducedMotion.current ? 0 : GLIDE);
  }

  export function reset() {
    camera.home(MARGIN, duration());
  }

  $effect(() => {
    const [targets, next] = [items, edges];
    untrack(() => {
      travel(targets);
      lines = next;
    });
    return () => cancelAnimationFrame(frame);
  });

  // Follow the revealed node when it changes or grows, not when it is moved.
  // A prop is read again with every change of its owner; these only when they do.
  const visit = $derived(visits);
  const beginning = $derived(start);
  const pinned = $derived(pin);
  /** Visit that was on screen when the content was replaced. */
  let left = -1;
  let begun = untrack(() => start);
  $effect(() => {
    void beginning;
    if (!ready || beginning === begun) return;
    begun = beginning;
    untrack(() => {
      left = visits;
      if (!onplace) reset();
    });
  });
  $effect(() => {
    if (!ready || !pinned) return;
    untrack(() => {
      const item = items.find((other) => other.id === pinned.id);
      if (item) camera.top(rectOf(item), MARGIN, duration());
    });
  });
  const watched = $derived(reveal === null ? undefined : sizes.get(reveal));
  const watchedKey = $derived(watched ? `${reveal} ${watched.width} ${watched.height}` : null);
  $effect(() => {
    if (!ready || watchedKey === null || visit === left) return;
    untrack(() => reveal !== null && !instant && show(reveal));
  });

  let framed = false;
  const members = $derived(items.map((item) => item.id).join("\n"));
  $effect(() => {
    void members;
    void visit;
    if (!ready || reveal !== null) return;
    untrack(() => {
      if (onplace) frameAll(framed ? duration() : 0);
      framed = true;
    });
  });
  $effect(() => {
    if (!ready || !onplace) return;
    // Use the space gained by resizing, unless somebody chose what to see.
    let first = true;
    const observer = new ResizeObserver(() => {
      if (!first && !moved) frameAll(0);
      first = false;
    });
    observer.observe(pane);
    return () => observer.disconnect();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class={["stage", { far: zoom < 0.7 }]}
  style:--zoom={zoom}
  bind:this={pane}
  onfocusin={(event) => {
    const target = event.target;
    if (!(target instanceof Element) || !target.matches(":focus-visible")) return;
    const id = target.closest<HTMLElement>(".svelte-flow__node")?.dataset["id"];
    if (id) show(id);
  }}
>
  <SvelteFlow
    bind:nodes
    bind:edges={lines}
    {nodeTypes}
    {edgeTypes}
    aria-label={label}
    initialViewport={{ x: MARGIN, y: MARGIN, zoom: 1 }}
    minZoom={0.15}
    maxZoom={2}
    nodesDraggable={draggable}
    nodesConnectable={false}
    nodesFocusable={false}
    edgesFocusable={false}
    elementsSelectable={false}
    deleteKey={null}
    panOnDrag={[0, 1]}
    zoomOnDoubleClick={false}
    nodeDragThreshold={4}
    paneDragThreshold={4}
    oninit={() => (ready = true)}
    onmovestart={(event) => {
      // Movements of the camera itself carry no event.
      if (!event) return;
      moved = true;
      trail = [];
      app.hover = null;
    }}
    onmove={(event, viewport) => {
      zoom = viewport.zoom;
      if (event && event.type !== "wheel") trail.push({ time: performance.now(), x: viewport.x, y: viewport.y });
    }}
    onmoveend={(event) => {
      if (event && event.type !== "wheel") glide();
    }}
    onnodeschange={(changes) => {
      const measured = new Map(sizes);
      for (const change of changes) {
        if (change.type === "dimensions" && change.dimensions) measured.set(change.id, change.dimensions);
      }
      sizes = measured;
    }}
    onnodeclick={({ node }) => onopen?.(node.id)}
    onnodecontextmenu={({ node, event }) => {
      const target = event.target;
      // Text of an open card keeps the menu of the browser.
      if (!onremove || (target instanceof Element && target.closest(".nopan.body"))) return;
      event.preventDefault();
      onremove(node.id);
    }}
    onnodedragstart={() => cancelAnimationFrame(frame)}
    onnodedragstop={({ nodes: dropped }) => {
      for (const node of dropped) onplace?.(node.id, node.position);
    }}
    onedgeclick={({ edge }) => onedge?.(edge.id)}
  >
    <Camera bind:this={camera} {onrearrange} />
  </SvelteFlow>
</div>
