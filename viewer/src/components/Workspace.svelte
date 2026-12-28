<script lang="ts">
  // Boxes on one side and a graph on the other, over one exploration state.
  import { tick, type Snippet } from "svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { closedBoxes, nextLimit, type Box } from "../lib/exploration/boxes";
  import { type BoxKey, toggle, type Exploration } from "../lib/exploration/explorer";
  import { readField } from "../lib/model/nodes";
  import type { BoxActions, GraphView } from "../lib/exploration/workspace";
  import BoxCanvas from "./BoxCanvas.svelte";
  import EdgeDetail from "./EdgeDetail.svelte";
  import FilterBar from "./FilterBar.svelte";
  import GraphCanvas from "./GraphCanvas.svelte";
  import HistoryBar from "./HistoryBar.svelte";
  import Layers from "./Layers.svelte";
  import Legend from "./Legend.svelte";
  import Reader from "./Reader.svelte";
  import Split from "./Split.svelte";

  let {
    model,
    title,
    count,
    exploration = $bindable(),
    levels,
    current,
    boxes,
    view,
    reveal,
    start,
    onopen,
    onclose,
    onrestart,
    tools,
    notice,
  }: {
    model: Model;
    title: string;
    /** Nodes that pass the filters. */
    count: number;
    exploration: Exploration;
    /** How faded each visited element is. */
    levels: ReadonlyMap<string, number>;
    /** The current element of this view. */
    current: string | undefined;
    boxes: Box[];
    view: GraphView;
    /** Box to keep in view. */
    reveal: BoxKey | null;
    /** Identifies what is asked for: another one starts from the beginning. */
    start: string;
    onopen: (id: string, key?: BoxKey) => void;
    onclose: (id: string) => void;
    onrestart: () => void;
    /** Controls of this view, next to the filters. */
    tools?: Snippet;
    notice?: Snippet;
  } = $props();

  let boxCanvas: BoxCanvas;
  let graphCanvas: GraphCanvas;
  let resizing = $state(false);
  let pin = $state.raw<{ id: string } | null>(null);
  let edge = $state<string | null>(null);
  let showingClosed = $state(false);
  const allBoxes = $derived([
    ...boxes,
    ...closedBoxes(model.world, exploration, showingClosed && exploration.closed.size > 0),
  ]);
  $effect(() => {
    if (exploration.closed.size === 0) showingClosed = false;
  });
  // What is drawn, not the model behind it, which may be read again at any time.
  const drawn = $derived(JSON.stringify([view.selection.nodes, view.selection.edges]));
  $effect(() => {
    void drawn;
    edge = null;
  });

  const reading = $derived(readField(model, app.reading));
  // Opening something, also from the graph, shows the cards again.
  const visits = $derived(exploration.visits);
  $effect(() => {
    void visits;
    app.reading = null;
  });

  async function restart() {
    onrestart();
    showingClosed = false;
    boxCanvas.reset();
    // Rearrange the graph after it has received the reset selection.
    await tick();
    graphCanvas.rearrange();
  }

  const actions: BoxActions = {
    open: (id, key) => onopen(id, key),
    close: (id) => onclose(id),
    fold: (id) => (exploration = { ...exploration, folded: toggle(exploration.folded, id) }),
    press: (button) => {
      if (button.action === "more") {
        exploration = nextLimit(exploration, button.parent, button.listed);
        pin = { id: button.last };
      } else {
        showingClosed = !showingClosed;
        if (showingClosed) pin = { id: button.key };
      }
    },
    restore: (id) => onopen(id),
    resize: (id, size, done) => {
      resizing = !done;
      const sizes = new Map(exploration.sizes);
      if (size) sizes.set(id, size);
      else sizes.delete(id);
      exploration = { ...exploration, sizes };
    },
  };
</script>

<h1 class="sr-only">{title}</h1>
<div class="row">
  <Layers bind:layers={() => exploration.layers, (layers) => (exploration = { ...exploration, layers })} />
  <FilterBar {model} {count} />
  {@render tools?.()}
  {#if exploration.closed.size > 0}
    <button
      onclick={() => {
        exploration = { ...exploration, closed: new Set() };
        showingClosed = false;
      }}
    >
      Restore closed ({exploration.closed.size})
    </button>
  {/if}
  {#if exploration.history.length > 0 || exploration.closed.size > 0}
    <button onclick={restart}>Start over</button>
  {/if}
</div>
<HistoryBar {model} history={app.visited.ids} {levels} {current} />
{@render notice?.()}

<div class="flex min-h-96 flex-1 flex-col gap-2">
  <Split name="Resize boxes and graph">
    {#snippet first()}
      <section
        class="boxes relative min-h-0 overflow-hidden rounded-lg border border-line bg-surface"
        aria-label="Boxes"
      >
        <div inert={reading !== null}>
          <BoxCanvas
            bind:this={boxCanvas}
            boxes={allBoxes}
            {reveal}
            {pin}
            {start}
            {actions}
            {resizing}
            visits={exploration.visits}
            label={`${title}: boxes`}
            onrearrange={() => (exploration = { ...exploration, sizes: new Map() })}
          />
        </div>
        {#if allBoxes.length === 0}<p class="pointer-events-none absolute inset-0 py-8 text-center text-muted">
            Nothing to show with these filters.
          </p>{/if}
        {#if reading}<Reader {...reading} onclose={() => (app.reading = null)} />{/if}
      </section>
    {/snippet}
    {#snippet second()}
      <section class="map relative min-h-0 overflow-hidden rounded-lg border border-line bg-surface" aria-label="Graph">
        <GraphCanvas
          bind:this={graphCanvas}
          {model}
          {view}
          visits={exploration.visits}
          drawing={`${start} ${[...exploration.layers].sort().join()}`}
          onedge={(key) => (edge = key)}
        />
        {#if edge}<EdgeDetail {model} {edge} onclose={() => (edge = null)} />{/if}
      </section>
    {/snippet}
  </Split>
  <Legend {model} {view} />
</div>
