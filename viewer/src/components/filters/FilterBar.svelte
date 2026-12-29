<script lang="ts">
  import { app, type Model } from "../../lib/app.svelte";
  import { filtersFromParams } from "../../lib/search/filters";
  import FacetFilter from "./FacetFilter.svelte";

  let { model, count }: { model: Model; count: number } = $props();

  const filters = $derived(filtersFromParams(app.navigator.route.params));
  const active = $derived(Object.values(filters.values).flat().length);

  function clear() {
    app.navigator.setParams({ q: null, ...Object.fromEntries(Object.keys(filters.values).map((key) => [key, null])) });
  }
</script>

<div class="flex flex-wrap items-center gap-x-3 gap-y-2" role="search">
  <input
    class="w-68"
    type="search"
    placeholder="Filter by ID or text"
    aria-label="Filter"
    value={filters.q}
    oninput={(event) => app.navigator.setParams({ q: event.currentTarget.value })}
  />
  {#each model.facets as facet (facet.key)}
    <FacetFilter
      {facet}
      selected={filters.values[facet.key] ?? []}
      onchange={(values) => app.navigator.setParams({ [facet.key]: values })}
    />
  {/each}
  {#if active > 0 || filters.q}
    <button onclick={clear}>Clear</button>
  {/if}
  <span class="text-muted" role="status">{count} of {model.nodes.length} nodes</span>
</div>
