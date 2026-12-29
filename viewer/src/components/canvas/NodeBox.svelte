<script lang="ts">
  import { ArrowUpRight, Minus, RotateCcw, X } from "@lucide/svelte";
  import { Handle, Position, type NodeProps } from "@xyflow/svelte";
  import { fade } from "svelte/transition";
  import { app } from "../../lib/app.svelte";
  import type { ElementBox } from "../../lib/exploration/boxes";
  import type { BoxActions } from "../../lib/exploration/workspace";
  import KindTag from "../ui/KindTag.svelte";
  import NodeCard from "../cards/NodeCard.svelte";
  import ResizeHandle from "./ResizeHandle.svelte";
  import StructureCard from "../cards/StructureCard.svelte";

  let { data }: NodeProps = $props();
  const { box, actions } = $derived(data as unknown as { box: ElementBox; actions: BoxActions });
  const model = $derived(app.model);
  const node = $derived(model?.byId.get(box.id));
  const element = $derived(model?.world.elements.get(box.id));

  /** Using an open card makes it the current one again. */
  function revive(event: MouseEvent) {
    if (!box.open || box.current || !(event.target instanceof Element)) return;
    // Links lead elsewhere, and folding or closing is not reading.
    if (event.target.closest("a, .icon, .resize") || !getSelection()?.isCollapsed) return;
    actions.open(box.id, box.key);
  }
</script>

{#snippet controls()}
  <span class="inline-flex items-center whitespace-nowrap">
    <button class="icon" aria-label={`Fold ${element?.name}`} title="Fold" onclick={() => actions.fold(box.id)}>
      <Minus size={14} aria-hidden="true" />
    </button>
    <button class="icon" aria-label={`Close ${element?.name}`} title="Close" onclick={() => actions.close(box.id)}>
      <X size={14} aria-hidden="true" />
    </button>
  </span>
{/snippet}

<Handle type="target" position={Position.Left} />
{#if model && element}
  <!-- With the keyboard, any button of the card does the same. -->
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    onclick={revive}
    class={[
      "box relative shrink-0 rounded-md border",
      box.open ? "open w-136 bg-surface" : "w-56",
      !box.open && !box.closed && (element.layer === "nodes" ? "bg-canvas" : "bg-raised"),
      box.closed ? "border-dashed bg-raised" : box.lit || box.current ? "border-action" : "border-line",
      { sized: box.open && box.size, "elsewhere border-dashed": box.elsewhere, current: box.current },
    ]}
    style:width={box.open && box.size ? `${box.size.width}px` : undefined}
    style:height={box.open && box.size ? `${box.size.height}px` : undefined}
    data-key={box.key}
    data-fade={box.fade || undefined}
    data-closed={box.closed ? "true" : undefined}
    in:fade|global={{ duration: 200 }}
  >
    {#if box.via && !box.open}<span class="block min-h-5.25 px-2.5 pt-1 text-xs text-muted">{box.via}</span>{/if}
    {#if box.open}
      {#if node}
        <NodeCard {model} {node} via={box.via} {controls} />
      {:else}
        <StructureCard {model} {element} via={box.via} {controls} />
      {/if}
      <ResizeHandle onresize={(size, done) => actions.resize(box.id, size, done)} />
    {:else}
      <!-- 52px plus both borders matches the initial tree layout. -->
      <button
        class="face flex min-h-13 w-full flex-col justify-center border-0 bg-transparent py-1 pr-6 pl-2.5 text-left"
        aria-label={box.closed ? `Restore ${element.name}` : undefined}
        title={box.closed
          ? `Closed: restore ${element.name}`
          : box.elsewhere
            ? `${element.name} is already open: go to its card`
            : element.detail}
        onclick={() => (box.closed ? actions.restore(box.id) : actions.open(box.id, box.key))}
      >
        <span class="flex items-center gap-2.5">
          <KindTag kind={element.kind} plain />
          <strong class={["max-w-full min-w-0 truncate text-sm", { id: node, "text-muted": box.closed }]}>
            {element.name}
          </strong>
          {#if box.closed}
            <RotateCcw class="ml-auto shrink-0 text-muted" size={14} aria-hidden="true" />
          {:else}
            {#if element.count !== undefined}<span class="ml-auto font-semibold">{element.count}</span>{/if}
            {#if element.pending.length > 0}
              <span
                class="badge bg-warning-soft text-warning"
                title={node ? element.pending.join(", ") : `${element.pending.length} need attention`}
              >
                !{node ? "" : ` ${element.pending.length}`}
              </span>
            {/if}
            {#if box.elsewhere}<span class="inline-flex items-center text-muted" aria-label="already open">
                <ArrowUpRight size={12} aria-hidden="true" />
              </span>{/if}
          {/if}
        </span>
        <span class="max-w-full truncate text-sm text-muted">
          {box.closed ? `Closed · ${element.detail}` : element.detail}
        </span>
      </button>
      {#if !box.closed}
        <button
          class="icon absolute top-1 right-1"
          aria-label={`Close ${element.name}`}
          title="Close"
          onclick={() => actions.close(box.id)}
        >
          <X size={14} aria-hidden="true" />
        </button>
      {/if}
    {/if}
  </div>
{/if}
<Handle type="source" position={Position.Right} />
