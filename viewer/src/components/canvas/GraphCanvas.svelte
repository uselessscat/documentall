<script lang="ts">
  // The graph of a workspace: Sigma draws it on the GPU, a worker places its
  // nodes, and here both follow what is open. Whoever moves a node wins: where
  // a hand has it, or left it, no layout takes it away.
  import { GraphStar, Locate, Maximize, Minus, Plus } from "@lucide/svelte";
  import Graph from "graphology";
  import Sigma from "sigma";
  import { untrack } from "svelte";
  import { cubicInOut } from "svelte/easing";
  import { prefersReducedMotion } from "svelte/motion";
  import type { Model } from "../../lib/app.svelte";
  import { circleOf, planLayout } from "../../lib/canvas/force-layout";
  import type { Point } from "../../lib/canvas/geometry";
  import { Layout } from "../../lib/canvas/layout";
  import LayoutWorker from "../../lib/canvas/layout-worker?worker&inline";
  import { FADE } from "../../lib/exploration/fade";
  import type { GraphView } from "../../lib/exploration/workspace";
  import { isDashed } from "../../lib/model/graph";
  import { edgeColor } from "../../lib/presentation/colors";
  import { renames } from "../../lib/session/model";
  import { writeNames } from "./graph-names";
  import { faded, graphOptions, type EdgeLook, type NodeLook, type Theme } from "./graph-style";

  let {
    model,
    view,
    visits,
    drawing,
    extent,
    onedge,
  }: {
    model: Model;
    view: GraphView;
    /** Grows when a node is visited, also when it is the same one. */
    visits: number;
    /** Another value is another drawing: everything is laid out again. */
    drawing: string;
    /** Another value rearranges what is already drawn. */
    extent: string;
    onedge: (edge: string) => void;
  } = $props();

  const DIMMED = 0.15;
  const [FARTHEST, CLOSEST] = [0.02, 5];
  /** Most that the camera zooms by itself to see a node and its relations. */
  const NEAREST = 1.5;
  const MARGIN = 24;
  const DURATION = 550;
  /** What goes far takes longer: it has to be followed with the eye. */
  const LONGEST = 1200;
  /** Places that come this often are already a movement. */
  const FLUID = 60;
  /** Between the dots of the background, as its style paints them. */
  const DOTS = 40;

  let pane: HTMLElement;
  let names: HTMLCanvasElement;
  let dots: HTMLElement;
  let ready = $state(false);
  let zoom = $state(1);
  let theme = $state.raw<Theme | null>(null);

  const graph = $derived(model.world.graph);
  const selection = $derived(view.selection);
  const focus = $derived(view.focus ?? null);
  /** Types and folders grow with what they hold. */
  function radius(id: string): number {
    const own = 8 + 3 * Math.log10(Math.max(1, model.world.elements.get(id)?.count ?? 1));
    return id === view.focus ? Math.max(13, own) : own;
  }
  const radii = $derived(new Map(selection.nodes.map((id) => [id, radius(id)])));
  const links = $derived(selection.edges.map((key) => graph.extremities(key)));
  const strength = (id: string) =>
    view.highlight && !view.highlight.nodes.has(id) ? DIMMED : (FADE[view.fade?.get(id) ?? 0] ?? 1);
  /** The selected one is seen in full, unless something else is asked for. */
  const shade = (id: string) => (id === view.focus && (view.highlight?.nodes.has(id) ?? true) ? 1 : strength(id));
  function nameOf(id: string): string {
    const element = model.world.elements.get(id);
    return element?.count === undefined ? id : `${element.name} (${element.count})`;
  }

  // What is on screen. Its y grows upwards, and that of the layout downwards.
  const drawn = new Graph<NodeLook, EdgeLook>({ multi: true, type: "directed" });
  let sigma: Sigma<NodeLook, EdgeLook> | null = null;
  /** Where every node is, or is going to. */
  let places = new Map<string, Point>();
  /** Placed by hand, until the graph is rearranged. */
  let fixed = new Set<string>();
  /** Node under the pointer that drags it. */
  let held: string | null = null;
  const seen = (id: string): Point => {
    const { x, y } = drawn.getNodeAttributes(id);
    return { x, y: -y };
  };

  const makeWorker = () => {
    try {
      return new LayoutWorker();
    } catch {
      return null;
    }
  };
  let heard = 0;
  const layout = new Layout(makeWorker(), (next, done) => {
    // Without motion, only where everything ends up is seen.
    if (prefersReducedMotion.current && !done) return;
    const since = performance.now() - heard;
    heard = performance.now();
    // What a hand has, or left somewhere, is not for the layout to say.
    for (const id of held === null ? fixed : [...fixed, held]) {
      const place = id === held ? seen(id) : places.get(id);
      if (place && next.has(id)) next.set(id, place);
    }
    places = next;
    const pace = live ? (since < FLUID ? 0 : Math.min(since, 200)) : done ? paceTo(next) : 150;
    travel(pace, done && !live ? cubicInOut : (part) => part);
    if (reframe && !moved) reframe(pace);
    if (done) reframe = null;
  });
  /** Its steps are the movement itself, as when dragging. */
  let live = false;
  /** Nodes are on their way. */
  let busy = $state(false);

  function put(next: (id: string) => Point | undefined) {
    drawn.updateEachNodeAttributes(
      (id, look) => {
        const place = id === held ? undefined : next(id);
        if (place) {
          look.x = place.x;
          look.y = -place.y;
        }
        return look;
      },
      { attributes: ["x", "y"] },
    );
  }
  function paceTo(targets: ReadonlyMap<string, Point>): number {
    let farthest = 0;
    drawn.forEachNode((id) => {
      const [from, to] = [seen(id), targets.get(id)];
      if (to) farthest = Math.max(farthest, Math.hypot(to.x - from.x, to.y - from.y));
    });
    return farthest < 0.5 ? 0 : Math.min(LONGEST, Math.max(DURATION, 1.25 * farthest));
  }
  let frame = 0;
  /** Everything goes together from where it is to its place. */
  function travel(time: number, ease: (part: number) => number) {
    cancelAnimationFrame(frame);
    const targets = places;
    if (time === 0 || prefersReducedMotion.current) {
      busy = layout.running;
      return put((id) => targets.get(id));
    }
    busy = true;
    const from = new Map(drawn.mapNodes((id) => [id, seen(id)]));
    let elapsed = 0;
    let last = performance.now();
    const step = (now: number) => {
      // A slow frame delays the movement instead of skipping part of it.
      elapsed += Math.min(40, Math.max(0, now - last));
      last = now;
      const part = ease(Math.min(1, elapsed / time));
      put((id) => {
        const [a, b] = [from.get(id), targets.get(id)];
        return a && b && { x: a.x + (b.x - a.x) * part, y: a.y + (b.y - a.y) * part };
      });
      if (elapsed < time) frame = requestAnimationFrame(step);
      else busy = layout.running;
    };
    frame = requestAnimationFrame(step);
  }

  // The camera, by the point in its middle and its zoom.
  let middle: Point = { x: 0, y: 0 };
  /** The person moved the canvas since the last automatic framing. */
  let moved = false;
  /** The last automatic framing, while places are still coming. */
  let reframe: ((time: number) => void) | null = null;
  const bounded = (value: number) => Math.min(CLOSEST, Math.max(FARTHEST, value));
  function look(at: Point, nearness: number, time: number) {
    if (!sigma) return;
    const state = { ...sigma.graphToFramedGraph({ x: at.x, y: -at.y }), ratio: 1 / bounded(nearness) };
    if (time === 0 || prefersReducedMotion.current) {
      void sigma.getCamera().cancelAnimation().setState(state);
    } else {
      void sigma.getCamera().animate(state, { duration: time, easing: "cubicInOut" });
    }
  }
  /** See all of a rectangle, with room for the names at its sides. */
  function fit(left: number, top: number, right: number, bottom: number, time: number, nearest = 1) {
    const [width, height] = [pane.clientWidth - 2 * MARGIN, pane.clientHeight - 2 * MARGIN];
    if (width <= 0 || height <= 0) return;
    const nearness = Math.min(nearest, width / (right - left + 60), height / (bottom - top + 30));
    look({ x: (left + right) / 2, y: (top + bottom) / 2 + 8 }, nearness, time);
  }
  function frameAll(time: number) {
    if (places.size === 0) return;
    let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
    for (const [id, { x, y }] of places) {
      const room = radii.get(id) ?? 0;
      left = Math.min(left, x - room);
      right = Math.max(right, x + room);
      top = Math.min(top, y - room);
      bottom = Math.max(bottom, y + room);
    }
    fit(left, top, right, bottom, time);
  }
  function fitCircle(place: Point, time: number) {
    const reach = focus === null ? 0 : circleOf(focus, links, radii);
    fit(place.x - reach, place.y - reach, place.x + reach, place.y + reach, time, NEAREST);
  }
  function frameFollowed(time: number) {
    const place = focus === null ? undefined : places.get(focus);
    if (!place || focus === null) return frameAll(time);
    if (view.following !== "fit") return look(place, zoom, time);
    fitCircle(place, time);
  }
  let refit = frameAll;
  function follow(how: (time: number) => void, time: number) {
    [refit, moved] = [how, false];
    reframe = layout.running ? how : null;
    how(time);
  }

  /** What is in sight is for the person to choose: only what is asked for moves it. */
  function keepView() {
    [reframe, moved] = [null, true];
  }
  function shake(heat: number) {
    live = true;
    cancelAnimationFrame(frame);
    layout.start({
      places: new Map(drawn.mapNodes((id) => [id, seen(id)])),
      links,
      radii,
      fixed,
      focus,
      heat,
      live: true,
    });
    busy = layout.running;
  }
  export function rearrange(): void {
    fixed = new Set();
    // With more, everything would shrink before finding its place.
    shake(0.5);
    keepView();
  }

  /** Model whose IDs the places use. */
  let placed = untrack(() => model);
  let previous: { drawing: string; extent: string; focus: string | null; links: [string, string][] } | null = null;
  /** A node with another name is still in its place. */
  function followNames() {
    if (placed === model) return;
    const names = renames(placed, model);
    placed = model;
    if (names.size === 0) return;
    const now = (id: string) => names.get(id) ?? id;
    places = new Map([...places].map(([id, point]) => [now(id), point]));
    fixed = new Set([...fixed].map(now));
    held = held && now(held);
    layout.rename(names);
    for (const [from, to] of names) {
      if (drawn.hasNode(from) && !drawn.hasNode(to)) drawn.addNode(to, drawn.getNodeAttributes(from));
    }
    if (previous) {
      previous.links = previous.links.map(([a, b]) => [now(a), now(b)]);
      previous.focus = previous.focus && now(previous.focus);
    }
  }

  /** Bring what is drawn to what is selected; `starts` is where new nodes appear. */
  function redraw(colors: Theme, starts: ReadonlyMap<string, Point>) {
    const wanted = new Set(selection.nodes);
    const wantedEdges = new Set(selection.edges);
    for (const key of drawn.edges()) if (!wantedEdges.has(key)) drawn.dropEdge(key);
    for (const id of drawn.nodes()) if (!wanted.has(id)) drawn.dropNode(id);
    for (const id of selection.nodes) {
      const { color = "gray", shape = "circle" } = model.kindStyles.get(graph.getNodeAttribute(id, "kind")) ?? {};
      const name = nameOf(id);
      const place = drawn.hasNode(id) ? seen(id) : (starts.get(id) ?? { x: 0, y: 0 });
      drawn.mergeNode(id, {
        x: place.x,
        y: -place.y,
        size: radii.get(id) ?? 8,
        strength: strength(id),
        shape,
        color: faded(id === view.focus ? colors.text : color, colors.surface, shade(id)),
        full: id === view.focus ? colors.text : color,
        ink: faded(colors.text, colors.surface, shade(id)),
        dimmed: view.highlight ? !view.highlight.nodes.has(id) : false,
        name,
        first: id === view.focus || (view.named?.has(id) ?? false),
        layer: id === view.focus ? "focus" : view.highlight?.nodes.has(id) ? "litNodes" : "nodes",
      });
    }
    for (const key of selection.edges) {
      const [source, target] = graph.extremities(key);
      const attributes = graph.getEdgeAttributes(key);
      const lit = view.highlight?.edges.has(key) ?? false;
      const color = edgeColor(model.edgeTypes, attributes);
      const look = {
        color,
        size: lit && view.highlight?.path ? 3 : 1.5,
        opacity: view.highlight && !lit ? DIMMED : Math.max(strength(source), strength(target)),
        gap: isDashed(attributes) ? `${color}00` : color,
        layer: lit ? "litLines" : "lines",
      } as const;
      // After a rename, the same key may join other names.
      if (drawn.hasEdge(key) && drawn.source(key) === source && drawn.target(key) === target) {
        drawn.mergeEdgeAttributes(key, look);
      } else {
        if (drawn.hasEdge(key)) drawn.dropEdge(key);
        drawn.addEdgeWithKey(key, source, target, look);
      }
    }
  }

  // Everything that has a place, and which ones are new or have to move.
  $effect(() => {
    if (!theme) return;
    const colors = theme;
    const next = { drawing, extent, focus, links };
    // Read here what changes how it looks, and not only where it is.
    void [view, radii];
    untrack(() => {
      followNames();
      const again = previous === null || previous.drawing !== next.drawing;
      const shaken = !again && previous?.extent !== next.extent;
      if (again || shaken) fixed = new Set();
      const same =
        !again &&
        !shaken &&
        previous?.focus === next.focus &&
        places.size === selection.nodes.length &&
        selection.nodes.every((id) => places.has(id)) &&
        JSON.stringify(previous.links) === JSON.stringify(next.links);
      if (same) return redraw(colors, places);

      layout.stop();
      const plan = planLayout(selection.nodes, links, {
        known: again ? new Map() : places,
        fixed,
        drawn: previous?.links ?? [],
        focus,
        previousFocus: previous?.focus ?? null,
        radii,
        shaken,
      });
      // A new node grows out of the one that brought it.
      const origins = new Map<string, Point>();
      if (!again) {
        for (const [a, b] of links) {
          for (const [id, other] of [
            [a, b],
            [b, a],
          ] as const) {
            if (!origins.has(id) && !places.has(id) && drawn.hasNode(other)) origins.set(id, seen(other));
          }
        }
      }
      previous = next;
      places = plan.start;
      if (held !== null && !places.has(held)) held = null;
      redraw(colors, new Map([...plan.start, ...origins]));
      live = false;
      heard = performance.now();
      if (plan.heat > 0) {
        layout.start({ places, links, radii, fixed: plan.held, focus, heat: plan.heat, live: false });
        // A hand that was already moving a node keeps it.
        if (held !== null) layout.hold(held, seen(held));
      }
      busy = layout.running;
      if (!busy) travel(paceTo(places), cubicInOut);
      if (shaken) keepView();
    });
  });

  /** Drawing that was already framed. */
  let framed: string | null = null;
  /** Visit that the camera already went to. */
  let gone = 0;
  const members = $derived(selection.nodes.join("\n"));
  $effect(() => {
    if (!ready || !members) return;
    const [visit, subject] = [visits, drawing];
    untrack(() => {
      // Another drawing is framed whole, and then only visits move the camera.
      const visiting = framed !== null && visit > 0 && visit !== gone;
      const time = framed === null ? 0 : DURATION;
      const another = framed !== subject;
      [gone, framed] = [visit, subject];
      if (visiting) follow(frameFollowed, time);
      else if (another) follow(frameAll, time);
    });
  });

  /** Colors as the browser resolves them: a canvas does not know the variables of the page. */
  function readTheme(): Theme {
    const { backgroundColor, color, fontFamily } = getComputedStyle(pane.parentElement!);
    return { surface: backgroundColor, text: color, font: fontFamily };
  }
  $effect(() => {
    const scheme = matchMedia("(prefers-color-scheme: dark)");
    const change = () => (theme = readTheme());
    change();
    scheme.addEventListener("change", change);
    return () => scheme.removeEventListener("change", change);
  });
  $effect(() => () => {
    cancelAnimationFrame(frame);
    layout.end();
  });

  $effect(() => {
    if (!theme) return;
    const before = untrack(() => ({ at: middle, zoom }));
    const { primitives, styles, settings } = graphOptions(theme);
    const renderer = new Sigma(drawn, pane, {
      primitives,
      styles,
      settings: {
        ...settings,
        minCameraRatio: 1 / CLOSEST,
        maxCameraRatio: 1 / FARTHEST,
        setNodeDragPosition: (id, { x, y }) => {
          drawn.mergeNodeAttributes(id, { x, y });
          places.set(id, { x, y: -y });
          layout.hold(id, { x, y: -y });
        },
      },
    }) as unknown as Sigma<NodeLook, EdgeLook>;
    sigma = renderer;
    const written = writeNames(names, renderer, theme);
    // Where the browser tests ask what is drawn: a canvas has no elements.
    Object.assign(pane, { sigma, names: written });
    // The dots go with the drawing, never too near each other. They are moved and
    // not painted again, which would take longer than drawing the graph.
    renderer.on("afterRender", () => {
      const origin = renderer.graphToViewport({ x: 0, y: 0 });
      const scale = 2 ** (Math.log2(zoom) - Math.floor(Math.log2(zoom)) - 1);
      const gap = DOTS * scale;
      const [x, y] = [origin.x, origin.y].map((at) => (((at % gap) + gap) % gap) - gap);
      dots.style.transform = `translate(${x}px, ${y}px) scale(${scale})`;
    });
    const camera = renderer.getCamera();
    camera.on("updated", (state) => {
      zoom = 1 / state.ratio;
      const { x, y } = renderer.framedGraphToGraph(state);
      middle = { x, y: -y };
    });
    look(before.at, before.zoom, 0);

    // Whoever takes the graph has it at once: nothing goes on moving under the hand.
    const touched = () => {
      moved = true;
      camera.cancelAnimation();
    };
    renderer.getMouseCaptor().on("wheel", touched);
    renderer.on("downStage", touched);
    renderer.on("nodeDragStart", ({ node }) => {
      held = node;
      touched();
      if (!layout.running) shake(0);
      layout.hold(node, seen(node));
    });
    renderer.on("nodeDragEnd", ({ node }) => {
      fixed.add(node);
      places.set(node, seen(node));
      held = null;
      layout.release();
    });
    renderer.on("clickNode", ({ node }) => view.onopen(node));
    renderer.on("rightClickNode", ({ node, event }) => {
      event.original.preventDefault();
      view.onremove(node);
    });
    renderer.on("clickEdge", ({ edge }) => onedge(edge));
    ready = true;

    let [width, height] = [pane.clientWidth, pane.clientHeight];
    const observer = new ResizeObserver(() => {
      if (pane.clientWidth === width && pane.clientHeight === height) return;
      [width, height] = [pane.clientWidth, pane.clientHeight];
      const at = middle;
      renderer.resize();
      renderer.refresh();
      // Use the space gained by resizing, unless somebody chose what to see.
      if (moved) look(at, zoom, 0);
      else refit(0);
    });
    observer.observe(pane);
    return () => {
      observer.disconnect();
      written.end();
      renderer.kill();
      sigma = null;
      ready = false;
    };
  });

  function nearer(times: number) {
    moved = true;
    look(middle, zoom * times, 200);
  }

  const canLocate = $derived(focus !== null && selection.nodes.includes(focus));
  function locate() {
    if (focus === null) return;
    const place = places.get(focus);
    if (!place) return;
    moved = true;
    fitCircle(place, 400);
  }
</script>

<div
  class="graph"
  data-nodes={selection.nodes.length}
  data-edges={selection.edges.length}
  data-zoom={zoom}
  aria-busy={busy}
>
  <div class="graph-dots" bind:this={dots}></div>
  <div class="graph-stage" bind:this={pane} aria-hidden="true"></div>
  <canvas class="graph-names" bind:this={names} aria-hidden="true"></canvas>
  <!-- What the canvas shows, for whoever cannot see it. -->
  <ul class="sr-only" aria-label={view.label}>
    {#each selection.nodes as id (id)}
      <li data-id={id}>{nameOf(id)}</li>
    {/each}
  </ul>
  <div class="graph-controls">
    <button aria-label="Zoom In" title="Zoom In" disabled={zoom >= CLOSEST} onclick={() => nearer(1.4)}>
      <Plus size={14} aria-hidden="true" />
    </button>
    <button aria-label="Zoom Out" title="Zoom Out" disabled={zoom <= FARTHEST} onclick={() => nearer(1 / 1.4)}>
      <Minus size={14} aria-hidden="true" />
    </button>
    <button aria-label="Fit View" title="Fit View" onclick={() => follow(frameAll, 400)}>
      <Maximize size={14} aria-hidden="true" />
    </button>
    <button aria-label="Locate" title="Locate" disabled={!canLocate} onclick={locate}>
      <Locate size={14} aria-hidden="true" />
    </button>
    <button aria-label="Rearrange" title="Rearrange" onclick={rearrange}>
      <GraphStar size={16} aria-hidden="true" />
    </button>
  </div>
</div>
