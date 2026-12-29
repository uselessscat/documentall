<script lang="ts">
  // Lives inside the flow to reach its viewport; also holds its controls.
  import {
    Background,
    ControlButton,
    Controls,
    useSvelteFlow,
    useSvelteFlowStore,
    useViewport,
    type Rect,
  } from "@xyflow/svelte";
  import { GraphStar, Locate, Maximize, Minus, Plus } from "@lucide/svelte";
  import { cubicInOut, cubicOut } from "svelte/easing";
  import type { Size } from "../../lib/canvas/geometry";

  let {
    onrearrange,
    onlocate = null,
    onfit = null,
  }: { onrearrange: () => void; onlocate?: (() => void) | null; onfit?: (() => void) | null } = $props();

  const flow = useSvelteFlow();
  const store = useSvelteFlowStore();
  const viewport = useViewport();
  const atMin = $derived(viewport.current.zoom <= store.minZoom);
  const atMax = $derived(viewport.current.zoom >= store.maxZoom);
  const options = (duration: number) => ({ duration, ease: cubicInOut, interpolate: "linear" as const });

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

  /** Change the zoom around the middle of the canvas, keeping it in sight. */
  export function zoomTo(next: number, area: Size, duration: number) {
    const { x, y, zoom } = flow.getViewport();
    const [cx, cy] = [area.width / 2, area.height / 2];
    const [flowX, flowY] = [(cx - x) / zoom, (cy - y) / zoom];
    void flow.setViewport({ x: cx - flowX * next, y: cy - flowY * next, zoom: next }, options(duration));
  }

  /** Put `rect` in the middle at zoom 1. */
  export function locate(rect: Rect, area: Size, duration: number) {
    const x = area.width / 2 - (rect.x + rect.width / 2);
    const y = area.height / 2 - (rect.y + rect.height / 2);
    void flow.setViewport({ x, y, zoom: 1 }, options(duration));
  }

  /** See all of `rect`, with `margin` around it, without zooming past `maxZoom`. */
  export function fit(rect: Rect, area: Size, margin: number, maxZoom: number, duration: number) {
    const width = Math.max(1, rect.width);
    const height = Math.max(1, rect.height);
    const zoom = Math.max(
      store.minZoom,
      Math.min(maxZoom, (area.width - 2 * margin) / width, (area.height - 2 * margin) / height),
    );
    const x = area.width / 2 - (rect.x + rect.width / 2) * zoom;
    const y = area.height / 2 - (rect.y + rect.height / 2) * zoom;
    void flow.setViewport({ x, y, zoom }, options(duration));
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
    disabled={!onfit}
    onclick={() => onfit?.()}
  >
    <Maximize size={14} aria-hidden="true" />
  </ControlButton>
  <ControlButton aria-label="Locate" title="Locate" disabled={!onlocate} onclick={() => onlocate?.()}>
    <Locate size={14} aria-hidden="true" />
  </ControlButton>
  <ControlButton aria-label="Rearrange" title="Rearrange" onclick={onrearrange}>
    <GraphStar size={16} aria-hidden="true" />
  </ControlButton>
</Controls>
