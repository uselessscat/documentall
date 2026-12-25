<script lang="ts">
  import { ArrowUpRight, Minus, X } from "@lucide/svelte";
  import { Handle, Position, type NodeProps } from "@xyflow/svelte";
  import { fade } from "svelte/transition";
  import { app } from "../lib/app.svelte";
  import type { ElementBox } from "../lib/exploration/boxes";
  import type { BoxActions } from "../lib/exploration/workspace";
  import KindTag from "./KindTag.svelte";
  import NodeCard from "./NodeCard.svelte";
  import ResizeHandle from "./ResizeHandle.svelte";
  import StructureCard from "./StructureCard.svelte";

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
  <span class="window">
    <button class="icon" aria-label={`Fold ${element?.name}`} title="Fold" onclick={() => actions.fold(box.id)}><Minus size={14} aria-hidden="true" /></button>
    <button class="icon" aria-label={`Close ${element?.name}`} title="Close" onclick={() => actions.close(box.id)}><X size={14} aria-hidden="true" /></button>
  </span>
{/snippet}

<Handle type="target" position={Position.Left} />
{#if model && element}
  <!-- With the keyboard, any button of the card does the same. -->
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    onclick={revive}
    class={["box", element.layer, { open: box.open, sized: box.open && box.size, elsewhere: box.elsewhere, current: box.current, lit: box.lit }]}
    style:width={box.open && box.size ? `${box.size.width}px` : undefined}
    style:height={box.open && box.size ? `${box.size.height}px` : undefined}
    data-key={box.key}
    data-fade={box.fade || undefined}
    in:fade|global={{ duration: 200 }}
  >
    {#if box.via && !box.open}<span class="via">{box.via}</span>{/if}
    {#if box.open}
      {#if node}
        <NodeCard {model} {node} via={box.via} {controls} />
      {:else}
        <StructureCard {model} {element} via={box.via} {controls} />
      {/if}
      <ResizeHandle onresize={(size, done) => actions.resize(box.id, size, done)} />
    {:else}
      <button class="face" title={box.elsewhere ? `${element.name} is already open: go to its card` : element.detail} onclick={() => actions.open(box.id, box.key)}>
        <span class="row"><KindTag kind={element.kind} plain /> <strong class={["clip", { id: node }]}>{element.name}</strong>
          {#if element.count !== undefined}<span class="count">{element.count}</span>{/if}
          {#if element.pending.length > 0}
            <span class="chip warn" title={node ? element.pending.join(", ") : `${element.pending.length} need attention`}
              >!{node ? "" : ` ${element.pending.length}`}</span>
          {/if}
          {#if box.elsewhere}<span class="muted already-open" aria-label="already open"><ArrowUpRight size={12} aria-hidden="true" /></span>{/if}
        </span>
        <span class="clip muted">{element.detail}</span>
      </button>
      <button class="icon close" aria-label={`Close ${element.name}`} title="Close" onclick={() => actions.close(box.id)}><X size={14} aria-hidden="true" /></button>
    {/if}
  </div>
{/if}
<Handle type="source" position={Position.Right} />
