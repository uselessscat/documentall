<script lang="ts">
  // Lives inside the flow to reach its viewport; also holds its controls.
  import { Background, ControlButton, Controls, getViewportForBounds, useSvelteFlow, type Rect } from "@xyflow/svelte";
  import { cubicInOut, cubicOut } from "svelte/easing";
  import type { Size } from "../lib/canvas/geometry";

  let { onrearrange }: { onrearrange: () => void } = $props();

  const flow = useSvelteFlow();
  const options = (duration: number) => ({ duration, ease: cubicInOut, interpolate: "linear" as const });

  export function fit(rect: Rect, area: Size, duration: number) {
    if (area.width === 0 || area.height === 0) return;
    void flow.setViewport(getViewportForBounds(rect, area.width, area.height, 0.15, 1, 0.08), options(duration));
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
    if (dx !== 0 || dy !== 0) void flow.setViewport({ x: x + dx, y: y + dy, zoom }, options(duration));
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
<Controls showLock={false} fitViewOptions={{ duration: 400, maxZoom: 1, padding: 0.08 }}>
  <ControlButton aria-label="Rearrange" title="Rearrange" onclick={onrearrange}>
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <circle cx="8" cy="8" r="2.4" /><circle cx="8" cy="1.8" r="1.8" /><circle cx="2.4" cy="12.4" r="1.8" />
      <circle cx="13.6" cy="12.4" r="1.8" /><path d="M8 8V2M8 8 2.4 12.4M8 8l5.6 4.4" stroke="currentColor" />
    </svg>
  </ControlButton>
</Controls>
