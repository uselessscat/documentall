<script lang="ts">
  import { tick } from "svelte";
  import { ChevronDown, ChevronRight, GripVertical, Pin, X } from "@lucide/svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel } from "../lib/model/kinds";
  import { applyFilters, filtersFromParams } from "../lib/search/filters";
  import type { ModelNode } from "../lib/model/types";
  import { tableRows, type Row } from "../lib/presentation/table";
  import CreateNode from "../components/editing/CreateNode.svelte";
  import FilterBar from "../components/filters/FilterBar.svelte";
  import KindTag from "../components/ui/KindTag.svelte";
  import RefLink from "../components/ui/RefLink.svelte";
  import SideCard from "../components/cards/SideCard.svelte";
  import SortableHead from "../components/ui/SortableHead.svelte";
  import Split from "../components/ui/Split.svelte";

  let { model }: { model: Model } = $props();

  const PAGE = 120;
  /** How far to the right each level goes, in rem: the arrow of a link is below the ID that it hangs from. */
  const STEP = 1.75;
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

  const { table } = app;
  // What is pinned stays whatever the filters and the order are, and is not listed again.
  const pinned = $derived(table.pinned.flatMap((id) => model.byId.get(id) ?? []));
  const listed = $derived(matches.filter(({ id }) => !table.pinned.includes(id)));

  // Only what every node has, whatever its type: the fields that a profile
  // declares are in the card. State columns appear when they say something.
  const columns = $derived([
    "id",
    "type",
    "file",
    "ack",
    "test",
    ...["needs attention"].filter((column) =>
      [...matches, ...[...pins, ...rows].map(({ node }) => node)].some((node) => cell(node, column) !== ""),
    ),
  ]);

  const opened = $derived(model.world.elements.get(app.navigator.route.params.get("open") ?? ""));

  /** The whole row opens its card; links, buttons and selected text keep their use. */
  function open(event: MouseEvent, id: string) {
    if (dropping || (event.target instanceof Element && event.target.closest("a, button"))) return;
    if (!getSelection()?.isCollapsed) return;
    app.navigator.go(app.href(id));
  }
  const close = () => app.navigator.setParams({ open: null });

  const sort = $derived(app.navigator.sort);

  function cell(node: ModelNode, column: string): string {
    if (column === "id") return node.id;
    if (column === "type") return kindLabel(model.profile, node.type);
    if (column === "ack") return node.ack_status;
    if (column === "test") {
      return (node.tests ?? []).map((test) => `${test.target} (${test.strategy}: ${test.status})`).join(", ");
    }
    if (column === "needs attention") return (model.attention.byNode.get(node.id) ?? []).join(", ");
    if (column === "file") return node.file;
    return "";
  }
  const sorted = $derived.by(() => {
    if (!sort.key) return listed;
    const direction = sort.descending ? -1 : 1;
    const collator = new Intl.Collator("en", { numeric: true });
    return listed.toSorted((a, b) => direction * collator.compare(cell(a, sort.key), cell(b, sort.key)));
  });
  const pins = $derived(tableRows(model, pinned, table.unfolded));
  const rows = $derived(tableRows(model, sorted.slice(0, limit), table.unfolded));

  // Pinned rows do not scroll with the rest, unless they leave it no room.
  let area = $state(0);
  let head = $state(0);
  let held = $state(0);
  let group = $state<HTMLElement>();
  const fixed = $derived(held < area / 2);

  /** Pinned node that is being dragged. */
  let dragged = $state<{ id: string; pointer: number } | null>(null);
  /** Dropping a row is not a click on it. */
  let dropping = false;
  function drag(event: PointerEvent) {
    if (dragged === null || event.pointerId !== dragged.pointer) return;
    if ((event.buttons & 1) === 0) {
      drop();
      return;
    }
    if (!group) return;
    const { id } = dragged;
    const heads = [...group.querySelectorAll<HTMLElement>("[data-pin]")];
    const edges = [...heads, null].map((row) => (row ?? group)?.getBoundingClientRect()[row ? "top" : "bottom"] ?? 0);
    // It goes after those whose middle, with what they have unfolded, is above the pointer.
    const above = heads.filter(
      (row, index) => row.dataset.pin !== id && event.clientY > ((edges[index] ?? 0) + (edges[index + 1] ?? 0)) / 2,
    );
    table.move(id, above.length);
  }
  function drop() {
    if (dragged === null) return;
    dragged = null;
    dropping = true;
    setTimeout(() => (dropping = false));
  }
  function endPointer(event: PointerEvent) {
    if (event.pointerId === dragged?.pointer) drop();
  }
  function cancelDrag(event: KeyboardEvent) {
    if (event.key === "Escape" && dragged !== null) {
      event.preventDefault();
      drop();
    }
  }
  async function step(event: KeyboardEvent & { currentTarget: HTMLElement }, id: string) {
    const by = { ArrowUp: -1, ArrowDown: 1 }[event.key];
    if (by === undefined) return;
    event.preventDefault();
    const handle = event.currentTarget;
    table.move(id, table.pinned.indexOf(id) + by);
    // Its row may be the one that changes place in the page.
    await tick();
    handle.focus();
  }

  const arranged = $derived(
    pins.length > 0 || rows.some(({ path }) => table.unfolded.has(path)) || sort.key !== "" || opened !== undefined,
  );
  function restart() {
    table.restart();
    app.navigator.setParams({ open: null, sort: null, dir: null });
  }
</script>

<svelte:window
  onpointermove={drag}
  onpointerup={endPointer}
  onpointercancel={endPointer}
  onblur={drop}
  onkeydown={cancelDrag}
/>

<div class="row justify-between">
  <h1>Table</h1>
  {#if app.source.canEdit}
    <button aria-pressed={creating} onclick={() => (creating = !creating)}>New document</button>
  {/if}
</div>
{#if creating && app.source.canEdit}<CreateNode {model} onclose={() => (creating = false)} />{/if}
<div class="row">
  <FilterBar {model} count={matches.length} />
  {#if arranged}<button title="Unpin and fold every row, close the card and clear the order" onclick={restart}>
      Start over
    </button>{/if}
</div>

{#snippet controls()}
  {#if opened}
    <button class="icon" aria-label={`Close ${opened.name}`} title="Close" onclick={close}>
      <X size={14} aria-hidden="true" />
    </button>
  {/if}
{/snippet}

{#snippet line(row: Row, movable: boolean)}
  {const { node, path, depth } = $derived(row)}
  {const unfolded = $derived(table.unfolded.has(path))}
  {const isPinned = $derived(table.pinned.includes(node.id))}
  <!-- With the keyboard, the link of its ID does the same. -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <tr
    class={{ "opacity-60": movable && dragged?.id === node.id }}
    aria-current={node.id === opened?.id ? "true" : undefined}
    data-pin={movable ? node.id : undefined}
    onclick={(event) => open(event, node.id)}
  >
    <td class="pr-0 pl-1.5">
      <div class="flex items-center">
        <button
          class={["icon", isPinned ? "text-action" : "text-muted"]}
          aria-label={`Pin ${node.id}`}
          aria-pressed={isPinned}
          title={isPinned ? "Unpin" : "Pin at the top"}
          onclick={() => table.pin(node.id)}
        >
          <Pin size={14} fill={isPinned ? "currentColor" : "none"} aria-hidden="true" />
        </button>
        {#if movable}
          <button
            class={["icon touch-none text-muted", dragged?.id === node.id ? "cursor-grabbing" : "cursor-grab"]}
            aria-label={`Move ${node.id} with the arrow keys`}
            title="Drag to reorder"
            onpointerdown={(event) => {
              if (event.button !== 0 || dragged !== null) return;
              event.preventDefault();
              dragged = { id: node.id, pointer: event.pointerId };
            }}
            onkeydown={(event) => step(event, node.id)}
          >
            <GripVertical size={14} aria-hidden="true" />
          </button>
        {/if}
      </div>
    </td>
    {#each columns as column (column)}
      {#if column === "id"}
        <!-- The arrow of a row is not part of its name. -->
        <th scope="row" class="relative pl-1" aria-label={`${row.relation} ${node.id}`.trim()}>
          <!-- One line for each row that it hangs from, below the arrow of that row. -->
          {#each { length: depth }, level}
            <span
              class="absolute inset-y-0 border-l border-muted/50"
              style:left={`${STEP * level + 1.1}rem`}
              aria-hidden="true"
            ></span>
          {/each}
          <span class="flex items-center" style:padding-left={`${STEP * depth}rem`}>
            <button
              class={["icon", unfolded ? "text-action" : "text-muted", !row.foldable && !unfolded && "invisible"]}
              aria-label={`Links of ${node.id}`}
              aria-expanded={unfolded}
              title={unfolded ? "Hide its links" : "Show its links below"}
              onclick={() => table.fold(path)}
            >
              {#if unfolded}<ChevronDown size={14} aria-hidden="true" />{:else}<ChevronRight
                  size={14}
                  aria-hidden="true"
                />{/if}
            </button>
            <span>
              {#if row.relation}<span class="text-muted">{row.relation}</span>{/if}
              <RefLink id={node.id} />
            </span>
          </span>
        </th>
      {:else if column === "type"}
        <td><KindTag kind={node.type} /></td>
      {:else if column === "file"}
        <td class="path">{node.file}</td>
      {:else if column === "test"}
        <td>{cell(node, column)}</td>
      {:else}
        <td>{cell(node, column).replaceAll("_", " ")}</td>
      {/if}
    {/each}
  </tr>
{/snippet}

{#snippet list()}
  <section aria-label="Nodes">
    {#if matches.length > 0 || pins.length > 0}
      <div class="table-scroll max-h-full" bind:clientHeight={area}>
        <!-- With collapsed borders, those of what is fixed would scroll. -->
        <table class="border-separate border-spacing-0">
          <SortableHead {columns} tools bind:height={head} />
          {#if pins.length > 0}
            <tbody
              class={["bg-surface [&>tr:last-child>*]:border-b-muted", fixed && "sticky z-1", dragged && "select-none"]}
              aria-label="Pinned"
              style:top={fixed ? `${head}px` : undefined}
              bind:this={group}
              bind:offsetHeight={held}
            >
              {#each pins as row (row.path)}{@render line(row, row.depth === 0)}{/each}
            </tbody>
          {/if}
          <tbody>
            {#each rows as row (row.path)}{@render line(row, false)}{/each}
          </tbody>
        </table>
      </div>
    {/if}
    {#if matches.length === 0}
      <p class="py-8 text-muted">No node matches these filters.</p>
    {/if}
    {#if sorted.length > limit}
      <button onclick={() => (limit += PAGE)}>Show more ({sorted.length - limit} left)</button>
    {/if}
  </section>
{/snippet}

{#snippet side()}
  <section class="side relative min-h-0" aria-label="Card">
    {#if opened}<SideCard {model} element={opened} {controls} />{/if}
  </section>
{/snippet}

<div class="listing flex min-h-96 flex-1 flex-col gap-2">
  <Split name="Resize table and card" first={list} second={opened ? side : undefined} />
</div>
