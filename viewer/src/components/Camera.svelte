<script lang="ts">
  // Lives inside the flow to reach its viewport; also holds its controls.
  import {
    Background,
    ControlButton,
    Controls,
    getViewportForBounds,
    useSvelteFlow,
    useSvelteFlowStore,
    useViewport,
    type Rect,
  } from "@xyflow/svelte";
  import { GraphStar, Maximize, Minus, Plus } from "@lucide/svelte";
  import { cubicInOut, cubicOut } from "svelte/easing";
  import type { Size } from "../lib/canvas/geometry";

  let { onrearrange }: { onrearrange: () => void } = $props();

  const flow = useSvelteFlow();
  const store = useSvelteFlowStore();
  const viewport = useViewport();
  const atMin = $derived(viewport.current.zoom <= store.minZoom);
  const atMax = $derived(viewport.current.zoom >= store.maxZoom);
  /** Zoom that a movement still going on will end with. */
  let aim = { zoom: 1, until: 0 };
  const options = (duration: number) => ({ duration, ease: cubicInOut, interpolate: "linear" as const });

  /** See all of `rect`, with `margin` pixels at its sides whatever the zoom, which is at most `nearest`. */
  export function fit(rect: Rect, area: Size, margin: number, duration: number, nearest = 1) {
    if (area.width === 0 || area.height === 0) return;
    const side = Math.min(margin, area.width / 4);
    const inner = getViewportForBounds(rect, area.width - 2 * side, area.height, 0.15, nearest, 0.04);
    const next = { ...inner, x: inner.x + side };
    aim = { zoom: next.zoom, until: performance.now() + duration };
    void flow.setViewport(next, options(duration));
  }

  /** Put the middle of `rect` in the middle of the canvas, as near as it is now. */
  export function center(rect: Rect, area: Size, duration: number) {
    if (area.width === 0 || area.height === 0) return;
    const zoom = performance.now() < aim.until ? aim.zoom : flow.getViewport().zoom;
    const x = area.width / 2 - (rect.x + rect.width / 2) * zoom;
    const y = area.height / 2 - (rect.y + rect.height / 2) * zoom;
    void flow.setViewport({ x, y, zoom }, options(duration));
  }

  /** Move only as far as needed to see `rect`; its start wins when it does not fit. */
  export function show(rect: Rect, area: Size, margin: number, duration: number) {
    const { x, y, zoom } = flow.getViewport();
    const shift = (start: number, size: number, room: number) => {
      if (start >= margin && start + size <= room - margin) return 0;
      if (start < margin || size > room - 2 * margin) return margin - start;
      return room - margin - (start + size);
    };
    const dx = shift(x + rect.x * zoom, rect.width * zoom, area.width);
    const dy = shift(y + rect.y * zoom, rect.height * zoom, area.height);
    // Already in sight: stay, also when an earlier movement was about to take it away.
    const still = dx === 0 && dy === 0;
    void flow.setViewport({ x: x + dx, y: y + dy, zoom }, options(still ? 0 : duration));
  }

  /** Put `rect` first in the column on screen. */
  export function top(rect: Rect, margin: number, duration: number) {
    const { x, zoom } = flow.getViewport();
    void flow.setViewport({ x, y: margin - rect.y * zoom, zoom }, options(duration));
  }

  export function glide(dx: number, dy: number, duration: number) {
    if (duration === 0) return;
    const { x, y, zoom } = flow.getViewport();
    void flow.setViewport({ x: x + dx, y: y + dy, zoom }, { duration, ease: cubicOut, interpolate: "linear" });
  }

  export function home(margin: number, duration: number) {
    void flow.setViewport({ x: margin, y: margin, zoom: 1 }, options(duration));
  }
</script>

<Background gap={20} />
<!-- Same look as every other button: only the layout comes from the library. -->
<Controls showZoom={false} showFitView={false} showLock={false}>
  <ControlButton
    class="svelte-flow__controls-zoomin"
    aria-label="Zoom In"
    title="Zoom In"
    onclick={() => flow.zoomIn()}
    disabled={atMax}
  >
    <Plus size={14} aria-hidden="true" />
  </ControlButton>
  <ControlButton
    class="svelte-flow__controls-zoomout"
    aria-label="Zoom Out"
    title="Zoom Out"
    onclick={() => flow.zoomOut()}
    disabled={atMin}
  >
    <Minus size={14} aria-hidden="true" />
  </ControlButton>
  <ControlButton
    class="svelte-flow__controls-fitview"
    aria-label="Fit View"
    title="Fit View"
    onclick={() => flow.fitView({ duration: 400, maxZoom: 1, padding: 0.08 })}
  >
    <Maximize size={14} aria-hidden="true" />
  </ControlButton>
  <ControlButton aria-label="Rearrange" title="Rearrange" onclick={onrearrange}>
    <GraphStar size={16} aria-hidden="true" />
  </ControlButton>
</Controls>
