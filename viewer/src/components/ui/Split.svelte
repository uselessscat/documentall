<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    first,
    second,
    name,
    rows = false,
  }: {
    first: Snippet;
    /** Without a second side, the first one has all the space. */
    second?: Snippet | undefined;
    name: string;
    /** One always above the other, inside a side of another split. */
    rows?: boolean;
  } = $props();

  // svelte-ignore state_referenced_locally
  const [KEY, DEFAULT] = rows ? ["dall-split-rows", 45] : ["dall-split", 62];
  const clamp = (value: number) => Math.min(88, Math.max(12, value));

  let container: HTMLElement;
  let width = $state(1000);
  let dragging = $state(false);
  let share = $state(stored());
  // Side by side, or one above the other when there is no room.
  const stacked = $derived(second !== undefined && (rows || width < 760));
  const tracks = $derived(!second ? "minmax(0, 1fr)" : `minmax(0, ${share}fr) 0.75rem minmax(0, ${100 - share}fr)`);

  function stored(): number {
    const value = Number(localStorage.getItem(KEY));
    return value > 0 ? clamp(value) : DEFAULT;
  }
  function set(value: number) {
    share = clamp(value);
    localStorage.setItem(KEY, String(Math.round(share)));
  }
  function drag(event: PointerEvent) {
    if (!dragging) return;
    const area = container.getBoundingClientRect();
    set(stacked ? ((event.clientY - area.top) / area.height) * 100 : ((event.clientX - area.left) / area.width) * 100);
  }
  function onkeydown(event: KeyboardEvent) {
    const steps: Record<string, number> = { ArrowLeft: -4, ArrowUp: -4, ArrowRight: 4, ArrowDown: 4 };
    const step = steps[event.key];
    if (step === undefined) return;
    event.preventDefault();
    set(share + step);
  }
</script>

<div
  class={["grid flex-1", stacked && !rows ? "min-h-192" : "min-h-0", dragging && "select-none"]}
  bind:this={container}
  bind:clientWidth={width}
  style:grid-template-columns={stacked ? "minmax(0, 1fr)" : tracks}
  style:grid-template-rows={stacked ? tracks : "minmax(0, 1fr)"}
>
  {@render first()}
  {#if second}
    <!-- A focusable separator is the ARIA pattern for a window splitter. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class={[
        "grid touch-none place-items-center before:rounded-xs before:content-[''] hover:before:bg-action",
        stacked ? "cursor-row-resize before:h-1 before:w-10" : "cursor-col-resize before:h-10 before:w-1",
        dragging ? "before:bg-action" : "before:bg-line",
      ]}
      role="separator"
      tabindex="0"
      aria-label={name}
      aria-orientation={stacked ? "horizontal" : "vertical"}
      aria-valuenow={Math.round(share)}
      aria-valuemin="12"
      aria-valuemax="88"
      title="Drag to resize, double click to reset"
      onpointerdown={(event) => {
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        dragging = true;
      }}
      onpointermove={drag}
      onpointerup={() => (dragging = false)}
      onpointercancel={() => (dragging = false)}
      ondblclick={() => set(DEFAULT)}
      {onkeydown}
    ></div>
    {@render second()}
  {/if}
</div>
