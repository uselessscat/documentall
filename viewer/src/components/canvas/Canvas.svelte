<script module lang="ts">
  import type { Edge, Node } from "@xyflow/svelte";
  import type { Point, Size } from "../../lib/canvas/geometry";

  export type Item = Node;
  export type { Edge, Size };
</script>

<script lang="ts">
  // The canvas behind the boxes of a workspace: its gestures, its controls and
  // its movement. What is drawn on it is up to the caller.
  import { SvelteFlow, type EdgeTypes, type NodeTypes } from "@xyflow/svelte";
  import { cubicInOut } from "svelte/easing";
  import { prefersReducedMotion } from "svelte/motion";
  import { untrack } from "svelte";
  import { app } from "../../lib/app.svelte";
  import type { Follow, Rect } from "../../lib/canvas/geometry";
  import Camera from "./Camera.svelte";

  let {
    items,
    edges,
    nodeTypes,
    edgeTypes = {},
    label,
    sizes = $bindable(new Map()),
    zoom = $bindable(1),
    pin = null,
    follow = null,
    start = "",
    instant = false,
    layoutBounds = null,
    onremove,
    onrearrange,
  }: {
    items: Item[];
    edges: Edge[];
    nodeTypes: NodeTypes;
    edgeTypes?: EdgeTypes;
    label: string;
    /** Node being visited, and what the camera does with it. */
    follow?: Follow | null;
    /** Bring this node to the top once: the list continues after it. */
    pin?: { id: string } | null;
    /** A change goes back to the beginning, where the new content is. */
    start?: string;
    /** Move without transition, following the pointer. */
    instant?: boolean;
    /** Measured size of each node. */
    sizes?: ReadonlyMap<string, Size>;
    /** Bounds of everything laid out at the given sizes. */
    layoutBounds?: ((sizes: ReadonlyMap<string, Size>) => Rect | null) | null;
    zoom?: number;
    /** Right button on a node. */
    onremove?: (id: string) => void;
    onrearrange: () => void;
  } = $props();

  const DURATION = 550;
  const MARGIN = 12;
  const MIN_ZOOM = 0.15;
  const duration = () => (prefersReducedMotion.current ? 0 : DURATION);

  let pane: HTMLElement;
  let camera: Camera;
  let ready = $state(false);
  let nodes = $state.raw<Node[]>([]);
  let lines = $state.raw<Edge[]>([]);
  let frame = 0;
  function draw(targets: Item[], placeOf: (item: Item, index: number) => Point) {
    const known = new Map(nodes.map((node) => [node.id, node]));
    nodes = targets.map((target, index) => {
      const measured = known.get(target.id)?.measured;
      const node = { ...target, position: placeOf(target, index) };
      return measured ? { ...node, measured } : node;
    });
  }

  /** Everything travels together from where it is now to its new place. */
  function travel(targets: Item[]) {
    cancelAnimationFrame(frame);
    const now = new Map(nodes.map((node) => [node.id, node.position]));
    const starts = targets.map((item) => now.get(item.id) ?? item.position);
    const farthest = targets.reduce((most, { position }, index) => {
      const start = starts[index] ?? position;
      return Math.max(most, Math.hypot(position.x - start.x, position.y - start.y));
    }, 0);
    const total = farthest < 0.5 || instant || prefersReducedMotion.current ? 0 : DURATION;
    let elapsed = 0;
    let last = performance.now();
    const step = (time: number) => {
      // A slow frame delays the movement instead of skipping part of it.
      elapsed += Math.min(40, Math.max(0, time - last));
      last = time;
      const progress = total === 0 ? 1 : Math.min(1, elapsed / total);
      const eased = cubicInOut(progress);
      draw(targets, ({ position }, index) => {
        const start = starts[index] ?? position;
        return { x: start.x + (position.x - start.x) * eased, y: start.y + (position.y - start.y) * eased };
      });
      if (progress < 1) frame = requestAnimationFrame(step);
    };
    step(last);
  }

  function rectOf(item: Item): Rect {
    const size = sizes.get(item.id) ?? { width: item.initialWidth ?? 0, height: item.initialHeight ?? 0 };
    const [ox, oy] = item.origin ?? [0, 0];
    const { x, y } = item.position;
    return { x: x - ox * size.width, y: y - oy * size.height, ...size };
  }

  const area = () => ({ width: pane.clientWidth, height: pane.clientHeight });

  function show(id: string) {
    const item = items.find((other) => other.id === id);
    if (item) {
      const rect = rectOf(item);
      const beside = follow?.id === id ? (follow.beside ?? 0) : 0;
      const extra = (rect.width + beside) * zoom <= area().width - 2 * MARGIN ? beside : 0;
      camera.show({ ...rect, width: rect.width + extra }, area(), MARGIN, duration());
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
      lines = next;
      travel(targets);
    });
    return () => cancelAnimationFrame(frame);
  });

  // A prop is read again with every change of its owner; these only when they do.
  const visit = $derived(follow?.visit ?? 0);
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
      left = visit;
      reset();
    });
  });
  $effect(() => {
    if (!ready || !pinned) return;
    untrack(() => {
      const item = items.find((other) => other.id === pinned.id);
      if (item) camera.top(rectOf(item), MARGIN, duration());
    });
  });
  // `show` also follows the node when it grows or moves, not when the camera moves.
  const revealed = $derived(follow?.mode === "show" ? follow.id : null);
  const watched = $derived(revealed === null ? undefined : sizes.get(revealed));
  const watchedPlace = $derived(revealed === null ? undefined : items.find((item) => item.id === revealed)?.position);
  const watchedKey = $derived(
    watched && watchedPlace
      ? `${revealed} ${watched.width} ${watched.height} ${watchedPlace.x} ${watchedPlace.y}`
      : null,
  );
  /**
   * Zooming changes the maximum height of an open card, and with it its size
   * and the places of the boxes. That is the screen changing, not a request to
   * follow the card: the camera stays where the zoom put it.
   */
  let zooming = false;
  let zoomFrame = 0;
  let nextZoomFrame = 0;
  function zoomSettled() {
    cancelAnimationFrame(zoomFrame);
    cancelAnimationFrame(nextZoomFrame);
    zoomFrame = requestAnimationFrame(() => {
      nextZoomFrame = requestAnimationFrame(() => (zooming = false));
    });
  }
  /** Last visit whose node was brought into view. */
  let followed = -1;
  $effect(() => {
    if (!ready || watchedKey === null || visit === left) return;
    untrack(() => {
      if (revealed === null || instant) return;
      const visiting = visit !== followed;
      if (zooming && !visiting) return;
      followed = visit;
      show(revealed);
    });
  });

  function locate() {
    if (!ready || revealed === null) return;
    camera.zoomTo(1, area(), 0);
    // At zoom 1 the card gets its final height; once it is measured, center it.
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        if (!ready || revealed === null) return;
        const item = items.find((other) => other.id === revealed);
        if (item) camera.locate(rectOf(item), area(), duration());
      });
    });
  }

  function fit() {
    if (!ready || !layoutBounds || items.length === 0) return;
    // Open cards get shorter as the zoom grows and taller as it shrinks, so
    // their final size is known from their content and the room they get.
    const cards = new Map<string, { natural: number; cap: number; border: number }>();
    for (const node of pane.querySelectorAll<HTMLElement>(".svelte-flow__node")) {
      const id = node.dataset["id"];
      const box = node.querySelector<HTMLElement>(".box.open:not(.sized)");
      const card = box?.querySelector<HTMLElement>(".card.full");
      if (!id || !box || !card) continue;
      const max = Number.parseFloat(getComputedStyle(card).maxHeight);
      if (!Number.isFinite(max)) continue;
      const style = getComputedStyle(box);
      const border = Number.parseFloat(style.borderTopWidth) + Number.parseFloat(style.borderBottomWidth);
      cards.set(id, { natural: card.scrollHeight + border, cap: max * zoom, border });
    }
    const sizesAt = (at: number) => {
      const next = new Map(sizes);
      for (const [id, { natural, cap, border }] of cards) {
        const size = next.get(id);
        if (size) next.set(id, { ...size, height: Math.min(natural, cap / at + border) });
      }
      return next;
    };
    const room = { width: area().width - 2 * MARGIN, height: area().height - 2 * MARGIN };
    const fits = (at: number) => {
      const bounds = layoutBounds(sizesAt(at));
      return bounds !== null && bounds.width * at <= room.width && bounds.height * at <= room.height;
    };
    let target = MIN_ZOOM;
    if (fits(1)) target = 1;
    else if (fits(MIN_ZOOM)) {
      // Larger zoom fits more tightly: find the largest that still shows it all.
      let [lo, hi] = [MIN_ZOOM, 1];
      for (let step = 0; step < 24; step += 1) {
        const mid = (lo + hi) / 2;
        if (fits(mid)) lo = mid;
        else hi = mid;
      }
      target = lo;
    }
    const bounds = layoutBounds(sizesAt(target));
    if (!bounds) return;
    camera.fit(bounds, area(), MARGIN, 1, duration());
  }

  $effect(() => {
    if (!ready) return;
    let first = true;
    const observer = new ResizeObserver(() => {
      if (first) {
        first = false;
        return;
      }
      untrack(() => {
        if (follow?.mode === "show") show(follow.id);
      });
    });
    observer.observe(pane);
    return () => observer.disconnect();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="stage"
  style:--zoom={zoom}
  style:--unzoom={1 / zoom}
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
    minZoom={MIN_ZOOM}
    maxZoom={2}
    nodesDraggable={false}
    nodesConnectable={false}
    nodesFocusable={false}
    edgesFocusable={false}
    elementsSelectable={false}
    deleteKey={null}
    panOnDrag={[0, 1]}
    zoomOnDoubleClick={false}
    paneDragThreshold={4}
    oninit={() => (ready = true)}
    onmovestart={(event) => {
      // Movements of the camera itself carry no event.
      if (event) trail = [];
    }}
    onmove={(event, viewport) => {
      if (viewport.zoom !== zoom) {
        zooming = true;
        cancelAnimationFrame(zoomFrame);
        cancelAnimationFrame(nextZoomFrame);
      }
      zoom = viewport.zoom;
      if (event && event.type !== "wheel") trail.push({ time: performance.now(), x: viewport.x, y: viewport.y });
    }}
    onmoveend={(event) => {
      if (zooming) zoomSettled();
      if (event && event.type !== "wheel") glide();
    }}
    onnodeschange={(changes) => {
      const measured = new Map(sizes);
      for (const change of changes) {
        if (change.type === "dimensions" && change.dimensions) measured.set(change.id, change.dimensions);
      }
      sizes = measured;
    }}
    onnodecontextmenu={({ node, event }) => {
      const target = event.target;
      // Text of an open card keeps the menu of the browser.
      if (!onremove || (target instanceof Element && target.closest(".nopan.body"))) return;
      event.preventDefault();
      onremove(node.id);
    }}
  >
    <Camera bind:this={camera} {onrearrange} onlocate={revealed !== null && watched ? locate : null} onfit={fit} />
  </SvelteFlow>
</div>
