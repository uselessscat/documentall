<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import { summary } from "../lib/model/nodes";
  import type { ModelNode } from "../lib/model/types";

  let {
    model,
    value = $bindable(),
    accepts,
    label,
  }: { model: Model; value: string; accepts: (node: ModelNode) => boolean; label: string } = $props();

  const listId = $props.id();
  let open = $state(false);
  let active = $state(0);
  const options = $derived(open ? model.search(value).filter(accepts).slice(0, 12) : []);
  const target = $derived(model.byId.get(value));

  function choose(node: ModelNode | undefined) {
    if (!node) return;
    value = node.id;
    open = false;
  }
  function onkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      open = true;
      const step = event.key === "ArrowDown" ? 1 : -1;
      active = Math.max(0, Math.min(options.length - 1, active + step));
    } else if (event.key === "Enter" && open && options[active]) {
      event.preventDefault();
      choose(options[active]);
    } else if (event.key === "Escape" && open) {
      event.stopPropagation();
      open = false;
    }
  }
</script>

<div class="picker">
  <input
    role="combobox"
    aria-label={label}
    aria-expanded={open && options.length > 0}
    aria-controls={listId}
    aria-autocomplete="list"
    aria-activedescendant={options[active] ? `${listId}-${active}` : undefined}
    placeholder="Search a node"
    bind:value
    oninput={() => {
      open = true;
      active = 0;
    }}
    onfocus={() => (open = true)}
    onblur={() => (open = false)}
    {onkeydown}
  />
  {#if target && !open}<span class="muted clip small">{summary(target)}</span>{/if}
  <ul id={listId} role="listbox" aria-label={`${label} options`} hidden={options.length === 0}>
    {#each options as node, index (node.id)}
      <li
        id={`${listId}-${index}`}
        role="option"
        aria-selected={index === active}
        onmousedown={(event) => {
          event.preventDefault();
          choose(node);
        }}
      >
        <strong>{node.id}</strong> <span class="muted">{summary(node)}</span>
      </li>
    {/each}
  </ul>
</div>
