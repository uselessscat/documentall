<script lang="ts">
  import { Combobox } from "bits-ui";
  import type { Model } from "../lib/app.svelte";
  import type { ModelNode } from "../lib/model/types";
  import KindTag from "./KindTag.svelte";

  let {
    model,
    value = $bindable(),
    accepts,
    label,
  }: { model: Model; value: string; accepts: (node: ModelNode) => boolean; label: string } = $props();

  let open = $state(false);
  const options = $derived(open ? model.search(value).map(({ node }) => node).filter(accepts).slice(0, 12) : []);
  const target = $derived(model.byId.get(value));
</script>

<div class="min-w-48 flex-1">
  <Combobox.Root type="single" bind:open inputValue={value} onValueChange={(id) => (value = id)} allowDeselect={false}>
    <Combobox.Input
      class="w-full text-sm"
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
            <strong>{node.id}</strong> <KindTag kind={node.type} />
          </Combobox.Item>
        {:else}
          <p class="text-muted p-2">No matching nodes</p>
        {/each}
      </Combobox.Content>
    </Combobox.Portal>
  </Combobox.Root>
</div>
