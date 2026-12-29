<script lang="ts">
  import { Combobox } from "bits-ui";
  import type { Model } from "../../lib/app.svelte";
  import type { ModelNode } from "../../lib/model/types";
  import KindTag from "../ui/KindTag.svelte";

  let {
    model,
    value = $bindable(),
    accepts,
    label,
  }: { model: Model; value: string; accepts: (node: ModelNode) => boolean; label: string } = $props();

  let open = $state(false);
  let box = $state<HTMLElement | null>(null);
  const options = $derived(
    open
      ? model
          .search(value)
          .map(({ node }) => node)
          .filter(accepts)
          .slice(0, 12)
      : [],
  );
  const target = $derived(model.byId.get(value));
</script>

<div
  class="flex min-w-48 flex-1 items-center gap-2 rounded-md border border-line bg-surface pr-2.5 focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-action"
  bind:this={box}
>
  <Combobox.Root type="single" bind:open inputValue={value} onValueChange={(id) => (value = id)} allowDeselect={false}>
    <Combobox.Input
      class="min-w-0 flex-1 border-0 bg-transparent outline-none"
      aria-label={label}
      placeholder="Search a node"
      onfocus={() => (open = true)}
      oninput={(event) => {
        value = event.currentTarget.value;
        open = true;
      }}
    />
    {#if target && !open}<KindTag kind={target.type} />{/if}
    <Combobox.Portal>
      <Combobox.Content
        aria-label={`${label} options`}
        customAnchor={box}
        sideOffset={4}
        align="start"
        class="z-60 max-h-64 w-[min(22rem,92vw)] overflow-auto rounded-xl bg-surface p-1 shadow-lg"
      >
        {#each options as node (node.id)}
          <Combobox.Item
            value={node.id}
            label={node.id}
            class="flex cursor-pointer items-center gap-2 rounded-md px-3 py-1.5 data-highlighted:bg-raised"
          >
            <strong>{node.id}</strong>
            <KindTag kind={node.type} />
          </Combobox.Item>
        {:else}
          <p class="p-2 text-muted">No matching nodes</p>
        {/each}
      </Combobox.Content>
    </Combobox.Portal>
  </Combobox.Root>
</div>
