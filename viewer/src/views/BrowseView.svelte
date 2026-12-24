<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel, summary } from "../lib/bundle";
  import { applyFilters, filtersFromParams } from "../lib/filters";
  import { nodeHref } from "../lib/router";
  import type { ModelNode } from "../lib/types";
  import Badges from "../components/Badges.svelte";
  import CreateNode from "../components/CreateNode.svelte";
  import FilterBar from "../components/FilterBar.svelte";
  import KindTag from "../components/KindTag.svelte";
  import RefLink from "../components/RefLink.svelte";

  let { model, mode }: { model: Model; mode: "cards" | "list" | "table" } = $props();

  const PAGE = 120;
  let limit = $state(PAGE);
  let creating = $state(false);

  const filters = $derived(filtersFromParams(app.route.params));
  const matches = $derived(applyFilters(model, model.search, filters));
  $effect(() => {
    void filters;
    limit = PAGE;
  });

  // One type selected: its profile fields are the columns. Otherwise, only
  // fields the matches share by name with most of the others make sense.
  const columns = $derived.by(() => {
    const kinds = [...new Set(matches.map((node) => node.kind))];
    const only = kinds.length === 1 && kinds[0] ? model.profile.types[kinds[0]] : undefined;
    const names = only ? Object.keys(only.fields) : ["title", "status", "priority", "owner"];
    return names.filter((name) => matches.some((node) => node.fields.some((field) => field.key === name)));
  });

  const values = (node: ModelNode, column: string) => node.fields.filter((field) => field.key === column);
  const sortKey = $derived(app.route.params.get("sort") ?? "");
  const descending = $derived(app.route.params.get("dir") === "desc");

  function cell(node: ModelNode, column: string): string {
    if (column === "id") return node.id;
    if (column === "type") return kindLabel(model.profile, node.kind);
    if (column === "ack") return node.ack_status;
    return values(node, column).map((field) => field.value).join(", ");
  }
  const rows = $derived.by(() => {
    if (mode !== "table" || !sortKey) return matches;
    const direction = descending ? -1 : 1;
    const collator = new Intl.Collator("en", { numeric: true });
    return matches.toSorted((a, b) => direction * collator.compare(cell(a, sortKey), cell(b, sortKey)));
  });
  const visible = $derived(rows.slice(0, limit));

  function sortBy(column: string) {
    const next = sortKey !== column ? [column, null] : descending ? [null, null] : [column, "desc"];
    app.setParams({ sort: next[0] ?? null, dir: next[1] ?? null });
  }
</script>

<div class="row spread">
  <h1>{mode === "cards" ? "Cards" : mode === "list" ? "List" : "Table"}</h1>
  {#if app.canEdit}
    <button aria-pressed={creating} onclick={() => (creating = !creating)}>New document</button>
  {/if}
</div>
{#if creating && app.canEdit}<CreateNode {model} onclose={() => (creating = false)} />{/if}
<FilterBar {model} count={matches.length} />

{#if matches.length === 0}
  <p class="empty">No node matches these filters.</p>
{:else if mode === "cards"}
  <ul class="cards">
    {#each visible as node (node.id)}
      <li>
        <a class="card" href={nodeHref(node.id)}>
          <div class="row"><KindTag kind={node.kind} /> <strong class="id">{node.id}</strong></div>
          <p>{summary(node)}</p>
          <div class="row"><Badges {node} compact /></div>
        </a>
      </li>
    {/each}
  </ul>
{:else if mode === "list"}
  <ul class="rows">
    {#each visible as node (node.id)}
      <li>
        <RefLink id={node.id} />
        <KindTag kind={node.kind} />
        <span class="clip">{summary(node)}</span>
        <Badges {node} compact />
      </li>
    {/each}
  </ul>
{:else}
  <div class="table-scroll">
    <table>
      <thead>
        <tr>
          {#each ["id", "type", ...columns, "ack"] as column (column)}
            <th aria-sort={sortKey !== column ? "none" : descending ? "descending" : "ascending"}>
              <button class="quiet" onclick={() => sortBy(column)}>
                {column.replaceAll("_", " ")}{sortKey === column ? (descending ? " ↓" : " ↑") : ""}
              </button>
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each visible as node (node.id)}
          <tr>
            <th scope="row"><RefLink id={node.id} /></th>
            <td><KindTag kind={node.kind} /></td>
            {#each columns as column (column)}
              <td>
                {#each values(node, column) as field, index (index)}
                  {index > 0 ? ", " : ""}{#if field.value_kind === "ref"}<RefLink id={field.value} />{:else}<span
                      class="cell">{field.value}</span
                    >{/if}
                {/each}
              </td>
            {/each}
            <td>{node.ack_status}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}
{#if rows.length > limit}
  <button onclick={() => (limit += PAGE)}>Show more ({rows.length - limit} left)</button>
{/if}
