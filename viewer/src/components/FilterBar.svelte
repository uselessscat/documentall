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

<div class="filters" role="search">
  <input
    type="search"
    placeholder="Filter by ID, title or text"
    aria-label="Filter"
    value={filters.q}
    oninput={(event) => app.navigator.setParams({ q: event.currentTarget.value })}
  />
  {#each model.facets as facet (facet.key)}
    {const selected = $derived(filters.values[facet.key] ?? [])}
    <details class="facet">
      <summary class={{ active: selected.length > 0 }}>
        {facet.label}{selected.length > 0 ? ` (${selected.length})` : ""}
      </summary>
      <div class="facet-options">
        {#each facet.options as option (option.value)}
          <label>
            <input
              type="checkbox"
              checked={selected.includes(option.value)}
              onchange={() => toggle(facet.key, option.value)}
            />
            <span>{option.label}</span>
            <span class="muted">{option.count}</span>
          </label>
        {/each}
      </div>
    </details>
  {/each}
  {#if active > 0 || filters.q}
    <button onclick={clear}>Clear</button>
  {/if}
  <span class="muted" role="status">{count} of {model.nodes.length} nodes</span>
</div>
