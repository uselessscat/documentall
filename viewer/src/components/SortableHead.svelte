<script lang="ts">
  // The header of a table whose order is in the address.
  import { ArrowDown, ArrowUp } from "@lucide/svelte";
  import { app } from "../lib/app.svelte";

  let { columns }: { columns: readonly string[] } = $props();

  const sort = $derived(app.navigator.sort);

  /** Ascending, descending and back to the original order. */
  function sortBy(column: string) {
    const next = sort.key !== column ? [column, null] : sort.descending ? [null, null] : [column, "desc"];
    app.navigator.setParams({ sort: next[0] ?? null, dir: next[1] ?? null });
  }
</script>

<thead>
  <tr>
    {#each columns as column (column)}
      <th aria-sort={sort.key !== column ? "none" : sort.descending ? "descending" : "ascending"}>
        <button class="inline-flex items-center gap-1 border-transparent bg-transparent p-0 text-inherit" onclick={() => sortBy(column)}>
          {column}
          {#if sort.key === column}
            {#if sort.descending}<ArrowDown size={13} aria-hidden="true" />{:else}<ArrowUp size={13} aria-hidden="true" />{/if}
          {/if}
        </button>
      </th>
    {/each}
  </tr>
</thead>
