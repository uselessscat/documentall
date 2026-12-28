<script module lang="ts">
  import type { Edge, Node } from "@xyflow/svelte";
  import type { Point, Size } from "../lib/canvas/geometry";

  /**
   * A node where it should end up; `from` is where a new one appears, and
   * `overhang` the pixels that its name takes at each side, whatever the zoom.
   */
  export type Item = Node & { from?: Point | undefined; overhang?: number };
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
  import type { Forces } from "../lib/canvas/force-layout";
  import { around, type Follow, type Rect } from "../lib/canvas/geometry";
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
    overview = false,
    start = "",
    instant = false,
    draggable = false,
    forces,
    onopen,
    onremove,
    onedge,
    onplace,
    onpin,
    onrest,
    onrearrange,
  }: {
    items: Item[];
    edges: Edge[];
    nodeTypes: NodeTypes;
    edgeTypes?: EdgeTypes;
    label: string;
    /** Node being visited, and what the camera does with it. */
    follow?: Follow | null;
    /** Everything is seen at first and when what is drawn changes without a visit. */
    overview?: boolean;
    /** Bring this node to the top once: the list continues after it. */
    pin?: { id: string } | null;
    /** A change goes back to the beginning, where the new content is. */
    start?: string;
    /** Move without transition, following the pointer. */
    instant?: boolean;
    /** Measured size of each node. */
    sizes?: ReadonlyMap<string, Size>;
    zoom?: number;
    draggable?: boolean;
    /** Makes nodes react to each other, from where they are, when one is dragged or all are rearranged. */
    forces?: (places: ReadonlyMap<string, Point>, heat: number) => Forces;
    onopen?: (id: string) => void;
    /** Right button on a node. */
    onremove?: (id: string) => void;
    onedge?: (id: string) => void;
    /** Nodes are somewhere else since they were last laid out. */
    onplace?: (places: ReadonlyMap<string, Point>) => void;
    /** A node was dropped, and stays there. */
    onpin?: (id: string) => void;
    /** Nodes that were reacting to each other are still again. */
    onrest?: () => void;
    onrearrange: () => void;
  } = $props();

  const DURATION = 550;
  /** In a graph, what goes far takes longer: it has to be followed with the eye. */
  const LONGEST = 1200;
  const MARGIN = 12;
  /** Most that the camera zooms by itself to see a node and its relations. */
  const NEAREST = 1.5;
  const duration = () => (prefersReducedMotion.current ? 0 : DURATION);

  let pane: HTMLElement;
  let camera: Camera;
  let ready = $state(false);
  let nodes = $state.raw<Node[]>([]);
  let lines = $state.raw<Edge[]>([]);
  let frame = 0;
  /** How long the last travel takes: the camera goes along. */
  let pace = DURATION;
  /** Where nodes were moved to since they were last laid out. */
  let displaced: ReadonlyMap<string, Point> = new Map();
  /** While it lasts, nodes react to each other. */
  let live: Forces | null = null;
  /** Node under the pointer that drags it. */
  let held: string | null = null;
  /** The person moved the canvas since the last automatic framing. */
  let moved = false;

  function draw(targets: Item[], placeOf: (item: Item, index: number) => Point) {
    const known = new Map(nodes.map((node) => [node.id, node]));
    nodes = targets.map((target, index) => {
      const { from: _from, overhang: _overhang, ...item } = target;
      const measured = known.get(item.id)?.measured;
      const node = { ...item, position: placeOf(target, index), dragging: item.id === held };
      return measured ? { ...node, measured } : node;
    });
  }
  function displace(places: ReadonlyMap<string, Point>) {
    displaced = places;
    onplace?.(places);
  }

  /** Each frame, the forces go on from where the last one left everything. */
  function react(done: () => void = () => {}) {
    cancelAnimationFrame(frame);
    let last = performance.now();
    const step = (time: number) => {
      if (!live) return;
      const reduced = prefersReducedMotion.current;
      // Without motion, only the dragged node moves until it is dropped.
      if (reduced && held !== null) return;
      // The same speed whatever the screen refreshes at.
      const ticks = reduced ? 1000 : Math.min(5, Math.max(1, Math.round((time - last) / 8)));
      last = time;
      if (live.advance(ticks)) {
        const places = live.places();
        displace(places);
        draw(items, (item) => places.get(item.id) ?? item.position);
        frame = requestAnimationFrame(step);
        return;
      }
      const places = live.places();
      displace(places);
      draw(items, (item) => places.get(item.id) ?? item.position);
      live = null;
      onrest?.();
      done();
    };
    frame = requestAnimationFrame(step);
  }
  const shown = () => new Map(nodes.map((node) => [node.id, node.position]));

  function drag(node: Node | undefined) {
    if (!node) return;
    if (!forces) return cancelAnimationFrame(frame);
    const begins = live === null || held !== node.id;
    live ??= forces(shown(), 0);
    held = node.id;
    live.hold(node.id, node.position);
    if (begins) react();
  }
  function drop(node: Node | undefined) {
    held = null;
    if (!node) return;
    displace(new Map([...displaced, [node.id, node.position]]));
    onpin?.(node.id);
    live?.release();
    if (live) react();
  }
  export function rearrange(): void {
    onrearrange();
    if (!forces) return;
    // With more, everything would shrink before finding its place.
    live = forces(shown(), 0.5);
    frameAll(duration());
    react(() => moved || frameAll(duration()));
  }

  /** Everything travels together from where it is now to its new place. */
  function travel(targets: Item[]) {
    cancelAnimationFrame(frame);
    const now = new Map(nodes.map((node) => [node.id, node.position]));
    const starts = targets.map((item) => now.get(item.id) ?? item.from ?? item.position);
    const farthest = targets.reduce((most, { position }, index) => {
      const start = starts[index] ?? position;
      return Math.max(most, Math.hypot(position.x - start.x, position.y - start.y));
    }, 0);
    pace = forces ? Math.min(LONGEST, Math.max(DURATION, 1.25 * farthest)) : DURATION;
    const total = farthest < 0.5 || instant || prefersReducedMotion.current ? 0 : pace;
    let elapsed = 0;
    let last = performance.now();
    const step = (time: number) => {
      // A slow frame delays the movement instead of skipping part of it.
      elapsed += Math.min(forces ? 20 : 40, Math.max(0, time - last));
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
    const { x, y } = displaced.get(item.id) ?? item.position;
    return { x: x - ox * size.width, y: y - oy * size.height, ...size };
  }

  // Labels reach further than the symbols they belong to.
  const labelled = ({ x, y, width, height }: Rect) => ({ x: x - 40, y, width: width + 80, height: height + 16 });
  const area = () => ({ width: pane.clientWidth, height: pane.clientHeight });

  const overhang = (framed: Item[]) => Math.max(MARGIN, ...framed.map((item) => item.overhang ?? 0));

  function frameAll(time: number) {
    refit = frameAll;
    if (items.length === 0) return;
    const rects = items.map(rectOf);
    const x = Math.min(...rects.map((rect) => rect.x));
    const y = Math.min(...rects.map((rect) => rect.y));
    const width = Math.max(...rects.map((rect) => rect.x + rect.width)) - x;
    const height = Math.max(...rects.map((rect) => rect.y + rect.height)) - y;
    camera.fit(labelled({ x, y, width, height }), area(), overhang(items), time);
    moved = false;
  }

  /** Whether there was a node to put in the middle. */
  function frameFollowed(time: number): boolean {
    const item = follow && items.find((other) => other.id === follow.id);
    if (!follow || !item) return false;
    refit = (later) => void (frameFollowed(later) || frameAll(later));
    const rect = rectOf(item);
    if (follow.mode === "fit") {
      camera.fit(around(rect, follow.reach ?? 0), area(), overhang([item]), time, NEAREST);
    } else {
      camera.center(rect, area(), time);
    }
    moved = false;
    return true;
  }
  /** The last automatic framing, to repeat it when the space changes. */
  let refit: (time: number) => void = frameAll;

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

  /** The forces go on while the graph and the focus they pull toward stay the same. */
  const drawing = $derived(
    JSON.stringify([items.map(({ id }) => id), edges.map(({ id }) => id), forces ? follow?.id : null]),
  );
  let reacting = "";
  $effect(() => {
    const [targets, next, now] = [items, edges, drawing];
    untrack(() => {
      lines = next;
      if (live && now === reacting) return react();
      reacting = now;
      live = null;
      displaced = new Map();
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
      if (!overview) reset();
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
  $effect(() => {
    if (!ready || watchedKey === null || visit === left) return;
    untrack(() => revealed !== null && !instant && show(revealed));
  });

  let framed = false;
  /** Visit that the camera already went to. */
  let gone = 0;
  const members = $derived(items.map((item) => item.id).join("\n"));
  $effect(() => {
    void visit;
    if (!ready || !overview || !members) return;
    untrack(() => {
      const time = framed && !prefersReducedMotion.current ? pace : 0;
      // Frame the whole graph first, then follow later visits.
      const visiting = framed && visit > 0 && visit !== gone;
      gone = visit;
      framed = true;
      if (!(visiting && frameFollowed(time))) frameAll(time);
    });
  });
  $effect(() => {
    if (!ready) return;
    let first = true;
    const observer = new ResizeObserver(() => {
      if (first) {
        first = false;
        return;
      }
      untrack(() => {
        // Use the space gained by resizing, unless somebody chose what to see.
        if (overview) {
          if (!moved) refit(0);
        } else if (follow?.mode === "show") {
          show(follow.id);
        }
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
    onnodedragstart={({ nodes: [node] }) => drag(node)}
    onnodedrag={({ nodes: [node] }) => drag(node)}
    onnodedragstop={({ nodes: [node] }) => drop(node)}
    onedgeclick={({ edge }) => onedge?.(edge.id)}
  >
    <Camera bind:this={camera} onrearrange={rearrange} />
  </SvelteFlow>
</div>
