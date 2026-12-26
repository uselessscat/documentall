<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { filtersFromParams } from "../lib/search/filters";

  let { model, count }: { model: Model; count: number } = $props();

  const filters = $derived(filtersFromParams(app.navigator.route.params));
  const active = $derived(Object.values(filters.values).flat().length);

  function toggle(key: string, value: string) {
    const current = filters.values[key] ?? [];
    app.navigator.setParams({
      [key]: current.includes(value) ? current.filter((item) => item !== value) : [...current, value],
    });
  }
  function clear() {
    app.navigator.setParams({ q: null, ...Object.fromEntries(Object.keys(filters.values).map((key) => [key, null])) });
  }
</script>

<div class="flex flex-wrap items-center gap-x-3 gap-y-2" role="search">
  <input
    class="w-68" type="search"
    placeholder="Filter by ID or text"
    aria-label="Filter"
    value={filters.q}
    oninput={(event) => app.navigator.setParams({ q: event.currentTarget.value })}
  />
  {#each model.facets as facet (facet.key)}
    {const selected = $derived(filters.values[facet.key] ?? [])}
    <details class="facet relative">
      <summary class={["cursor-pointer rounded-md border bg-surface px-2.5 py-1 capitalize", selected.length ? "border-action text-action" : "border-line"]}>
        {facet.label}{selected.length > 0 ? ` (${selected.length})` : ""}
      </summary>
      <div class="absolute z-4 mt-1 max-h-80 min-w-52 overflow-auto rounded-md border border-line bg-surface p-1.5 shadow-lg">
        {#each facet.options as option (option.value)}
          <label class="flex items-center gap-2 px-1 py-1 whitespace-nowrap">
            <input
              type="checkbox"
              checked={selected.includes(option.value)}
              onchange={() => toggle(facet.key, option.value)}
            />
            <span>{option.label}</span>
            <span class="ml-auto text-muted">{option.count}</span>
          </label>
        {/each}
      </div>
    </details>
  {/each}
  {#if active > 0 || filters.q}
    <button onclick={clear}>Clear</button>
  {/if}
  <span class="text-muted" role="status">{count} of {model.nodes.length} nodes</span>
</div>
