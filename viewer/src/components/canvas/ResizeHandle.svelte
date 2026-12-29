<script lang="ts">
  // Resizes the element it is in, inside a canvas that may be zoomed.
  import { useSvelteFlow } from "@xyflow/svelte";
  import type { Size } from "../../lib/canvas/geometry";

  let { onresize }: { onresize: (size: Size | null, done: boolean) => void } = $props();

  const flow = useSvelteFlow();
  type Edge = "right" | "bottom" | "corner";
  let start: { x: number; y: number; size: Size; edge: Edge } | null = null;
  let last: Size | null = null;

  const limit = (width: number, height: number): Size => ({
    width: Math.round(Math.min(1600, Math.max(280, width))),
    height: Math.round(Math.min(2400, Math.max(140, height))),
  });
  function sizeOf(target: EventTarget | null): Size {
    const parent = target instanceof HTMLElement ? target.parentElement : null;
    return { width: parent?.offsetWidth ?? 0, height: parent?.offsetHeight ?? 0 };
  }
  function begin(event: PointerEvent, edge: Edge) {
    if (event.button !== 0 || !(event.currentTarget instanceof HTMLElement)) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    last = null;
    start = { x: event.clientX, y: event.clientY, size: sizeOf(event.currentTarget), edge };
  }
  function drag(event: PointerEvent) {
    if (!start) return;
    const zoom = flow.getZoom();
    const { size, edge } = start;
    last = limit(
      size.width + (edge === "bottom" ? 0 : (event.clientX - start.x) / zoom),
      size.height + (edge === "right" ? 0 : (event.clientY - start.y) / zoom),
    );
    onresize(last, false);
  }
  function end() {
    if (last) onresize(last, true);
    start = null;
    last = null;
  }
  function onkeydown(event: KeyboardEvent) {
    const steps: Record<string, [number, number]> = {
      ArrowLeft: [-40, 0],
      ArrowRight: [40, 0],
      ArrowUp: [0, -40],
      ArrowDown: [0, 40],
    };
    const step = steps[event.key];
    if (!step) return;
    event.preventDefault();
    const { width, height } = sizeOf(event.currentTarget);
    onresize(limit(width + step[0], height + step[1]), true);
  }
</script>

{#each ["right", "bottom", "corner"] as const as edge (edge)}
  <button
    class={[
      "resize nopan absolute z-2 touch-none border-0 bg-transparent p-0",
      {
        "right top-0 -right-1 h-full w-2 cursor-ew-resize": edge === "right",
        "bottom -bottom-1 left-0 h-2 w-full cursor-ns-resize": edge === "bottom",
        "corner right-0 bottom-0 size-4 cursor-nwse-resize text-muted hover:text-action": edge === "corner",
      },
    ]}
    tabindex={edge === "corner" ? 0 : -1}
    aria-hidden={edge === "corner" ? undefined : "true"}
    aria-label="Resize card with the arrow keys"
    title="Drag to resize, double click to reset"
    onpointerdown={(event) => begin(event, edge)}
    onpointermove={drag}
    onpointerup={end}
    onpointercancel={end}
    ondblclick={() => onresize(null, true)}
    {onkeydown}
  ></button>
{/each}
