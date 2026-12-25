<script lang="ts">
  import { ArrowDown, ArrowUp, X } from "@lucide/svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel } from "../lib/model/kinds";
  import { applyFilters, filtersFromParams } from "../lib/search/filters";
  import { readField } from "../lib/model/nodes";
  import { nodeHref } from "../lib/navigation/router";
  import type { ModelNode } from "../lib/model/types";
  import CreateNode from "../components/CreateNode.svelte";
  import FilterBar from "../components/FilterBar.svelte";
  import KindTag from "../components/KindTag.svelte";
  import NodeCard from "../components/NodeCard.svelte";
  import Reader from "../components/Reader.svelte";
  import RefLink from "../components/RefLink.svelte";
  import Split from "../components/Split.svelte";
  import StructureCard from "../components/StructureCard.svelte";

  let { model }: { model: Model } = $props();

  const PAGE = 120;
  let limit = $state(PAGE);
  let creating = $state(false);

  const filters = $derived(filtersFromParams(app.navigator.route.params));
  const matches = $derived(applyFilters(model, model.search, filters));
  // Opening or sorting changes the address too, but not what is listed.
  const asked = $derived(JSON.stringify(filters));
  $effect(() => {
    void asked;
    limit = PAGE;
  });

  // Only what every node has, whatever its type: the fields that a profile
  // declares are in the card. State columns appear when they say something.
  const columns = $derived([
    "id",
    "type",
    "file",
    "ack",
    "_test",
    ...["needs attention"].filter((column) => matches.some((node) => cell(node, column) !== "")),
  ]);

  const opened = $derived(model.world.elements.get(app.navigator.route.params.get("open") ?? ""));
  const node = $derived(opened && model.byId.get(opened.id));
  const reading = $derived(readField(model, app.reading));

  /** The whole row opens its card; links and selected text keep their use. */
  function open(event: MouseEvent, id: string) {
    if (event.target instanceof Element && event.target.closest("a")) return;
    if (!getSelection()?.isCollapsed) return;
    app.navigator.go(app.href(id));
  }
  const close = () => app.navigator.setParams({ open: null });

  const sortKey = $derived(app.navigator.route.params.get("sort") ?? "");
  const descending = $derived(app.navigator.route.params.get("dir") === "desc");

  function cell(node: ModelNode, column: string): string {
    if (column === "id") return node.id;
    if (column === "type") return kindLabel(model.profile, node.kind);
    if (column === "ack") return node.ack_status;
    if (column === "_test") {
      return (node.tests ?? [])
        .map((test) => `${test.target} (${test.strategy}: ${test.status})`)
        .join(", ");
    }
    if (column === "needs attention") return (model.attention.byNode.get(node.id) ?? []).join(", ");
    if (column === "file") return node.file;
    return "";
  }
  const rows = $derived.by(() => {
    if (!sortKey) return matches;
    const direction = descending ? -1 : 1;
    const collator = new Intl.Collator("en", { numeric: true });
    return matches.toSorted((a, b) => direction * collator.compare(cell(a, sortKey), cell(b, sortKey)));
  });
  const visible = $derived(rows.slice(0, limit));

  function sortBy(column: string) {
    const next = sortKey !== column ? [column, null] : descending ? [null, null] : [column, "desc"];
    app.navigator.setParams({ sort: next[0] ?? null, dir: next[1] ?? null });
  }
</script>

<div class="row spread">
  <h1>Table</h1>
  {#if app.source.canEdit}
    <button aria-pressed={creating} onclick={() => (creating = !creating)}>New document</button>
  {/if}
</div>
{#if creating && app.source.canEdit}<CreateNode {model} onclose={() => (creating = false)} />{/if}
<FilterBar {model} count={matches.length} />

{#snippet controls()}
  {#if opened}
    <a class="small" href={nodeHref(opened.id)}>Open in Explore</a>
    <button class="icon" aria-label={`Close ${opened.name}`} title="Close" onclick={close}><X size={14} aria-hidden="true" /></button>
  {/if}
{/snippet}

{#snippet list()}
  <section aria-label="Nodes">
    {#if matches.length === 0}
      <p class="empty">No node matches these filters.</p>
    {:else}
      <div class="table-scroll">
        <table>
          <thead>
            <tr>
              {#each columns as column (column)}
                <th aria-sort={sortKey !== column ? "none" : descending ? "descending" : "ascending"}>
                  <button class="quiet" onclick={() => sortBy(column)}>
                    {column}
                    {#if sortKey === column}
                      {#if descending}<ArrowDown size={13} aria-hidden="true" />{:else}<ArrowUp size={13} aria-hidden="true" />{/if}
                    {/if}
                  </button>
                </th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each visible as item (item.id)}
              <!-- With the keyboard, the link of its ID does the same. -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <tr aria-current={item.id === opened?.id ? "true" : undefined} onclick={(event) => open(event, item.id)}>
                {#each columns as column (column)}
                  {#if column === "id"}
                    <th scope="row"><RefLink id={item.id} /></th>
                  {:else if column === "type"}
                    <td><KindTag kind={item.kind} /></td>
                  {:else if column === "file"}
                    <td class="path">{item.file}</td>
                  {:else if column === "_test"}
                    <td>{cell(item, column)}</td>
                  {:else}
                    <td>{cell(item, column).replaceAll("_", " ")}</td>
                  {/if}
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
    {#if rows.length > limit}
      <button onclick={() => (limit += PAGE)}>Show more ({rows.length - limit} left)</button>
    {/if}
  </section>
{/snippet}

{#snippet side()}
  <section class="side" aria-label="Card">
    {#if opened}
      <div class="under" inert={reading !== null}>
        {#key opened.id}
          {#if node}
            <NodeCard {model} {node} {controls} />
          {:else}
            <StructureCard {model} element={opened} {controls} />
          {/if}
        {/key}
      </div>
      {#if reading}<Reader {...reading} onclose={() => (app.reading = null)} />{/if}
    {/if}
  </section>
{/snippet}

<div class="workspace listing">
  <Split name="Resize table and card" first={list} second={opened ? side : undefined} />
</div>
