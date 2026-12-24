<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { isA, summary } from "../lib/bundle";
  import { pathTo, trace, type Direction, type Selection } from "../lib/graph";
  import GraphCanvas from "../components/GraphCanvas.svelte";
  import KindTag from "../components/KindTag.svelte";
  import RefLink from "../components/RefLink.svelte";
  import RefPicker from "../components/RefPicker.svelte";

  let { model }: { model: Model } = $props();

  const std = (names: string[]) => names.map((name) => `_std::docs::${name}`);
  const CHAINS: Record<string, { label: string; kinds: string[] | null }> = {
    all: { label: "Every type", kinds: null },
    requirements: {
      label: "Obligation → requirement → criterion → rule → decision",
      kinds: std(["obligation", "fr", "nfr", "ac", "process", "activity", "rule", "adr", "decision"]),
    },
    process: {
      label: "Process → activities, rules and indicators",
      kinds: std(["process", "activity", "rule", "kpi", "boundary", "decision"]),
    },
  };
  const MAX_NODES = 200;

  const params = $derived(app.route.params);
  const chain = $derived(params.get("chain") ?? "all");
  const direction = $derived((params.get("direction") ?? "both") as Direction);
  const depth = $derived(Math.min(8, Math.max(1, Number(params.get("depth")) || 3)));
  // Default start: the best connected node tells the most.
  const fallback = $derived(
    model.nodes.reduce<string>(
      (best, node) =>
        best === "" || model.graph.degree(node.id) > model.graph.degree(best) ? node.id : best,
      "",
    ),
  );
  const start = $derived(params.get("from") ?? fallback);
  let typed = $derived(start);
  const goal = $derived(params.get("to"));

  const steps = $derived.by(() => {
    const kinds = CHAINS[chain]?.kinds ?? null;
    const accepts = (id: string) => {
      const kind = model.byId.get(id)?.kind;
      return kinds === null || (kind !== undefined && kinds.some((base) => isA(model.profile, kind, base)));
    };
    return trace(model.graph, start, { depth, direction, accepts });
  });
  const shown = $derived([...steps.values()].slice(0, MAX_NODES));
  const levels = $derived(Map.groupBy(shown, (step) => step.depth));
  const path = $derived(goal ? pathTo(steps, goal) : []);
  const highlight = $derived(
    path.length > 1
      ? {
          nodes: new Set(path.map((step) => step.id)),
          edges: new Set(path.flatMap((step) => step.edge ?? [])),
        }
      : null,
  );
  const selection = $derived.by((): Selection => {
    const ids = new Set(shown.map((step) => step.id));
    const edges: string[] = [];
    for (const id of ids) {
      model.graph.forEachOutEdge(id, (key, _attributes, _source, target) => {
        if (ids.has(target)) edges.push(key);
      });
    }
    return { nodes: [...ids], edges: edges.slice(0, 800), truncated: steps.size > shown.length };
  });

  $effect(() => {
    if (typed !== start && model.byId.has(typed)) app.setParams({ from: typed, to: null });
  });

  /** How a step reads from the previous one, e.g. `derives_from →`. */
  function link(edge: string | null, id: string): string {
    if (!edge) return "";
    const attributes = model.graph.getEdgeAttributes(edge);
    const name = attributes.role ?? attributes.field;
    if (model.graph.target(edge) === id) return `${name} →`;
    return attributes.inverse ? `${attributes.inverse} →` : `← ${name}`;
  }
</script>

<h1>Traceability</h1>
<div class="filters">
  <div class="inline-field">From <RefPicker {model} label="Start node" bind:value={typed} accepts={() => true} /></div>
  <label>
    Chain
    <select value={chain} onchange={(event) => app.setParams({ chain: event.currentTarget.value, to: null })}>
      {#each Object.entries(CHAINS) as [key, option] (key)}<option value={key}>{option.label}</option>{/each}
    </select>
  </label>
  <label>
    Direction
    <select value={direction} onchange={(event) => app.setParams({ direction: event.currentTarget.value, to: null })}>
      <option value="both">Both</option>
      <option value="out">Outgoing</option>
      <option value="in">Incoming</option>
    </select>
  </label>
  <label>
    Depth
    <input
      type="number"
      min="1"
      max="8"
      value={depth}
      onchange={(event) => app.setParams({ depth: event.currentTarget.value, to: null })}
    />
  </label>
  <span class="muted" role="status">
    {steps.size} nodes reached{selection.truncated ? `, nearest ${MAX_NODES} shown` : ""}
  </span>
</div>

{#if steps.size === 0}
  <p class="empty">Choose a start node.</p>
{:else}
  {#if path.length > 1}
    <p class="chain" data-testid="chain">
      {#each path as step (step.id)}
        {#if step.edge}<span class="muted">{link(step.edge, step.id).replaceAll("_", " ")}</span>{/if}
        <RefLink id={step.id} />
      {/each}
      <button class="quiet" onclick={() => app.setParams({ to: null })}>Clear path</button>
    </p>
  {:else}
    <p class="muted">Select a node below or in the graph to highlight the shortest path to it.</p>
  {/if}
  <GraphCanvas
    {model}
    {selection}
    {highlight}
    focus={start}
    label={`Trace from ${start}`}
    onnode={(id) => app.setParams({ to: id === start ? null : id })}
    onedge={(edge) => {
      const [source, target] = model.graph.extremities(edge);
      const far = (steps.get(source)?.depth ?? 0) > (steps.get(target)?.depth ?? 0) ? source : target;
      app.setParams({ to: far });
    }}
  />
  <div class="levels">
    {#each levels as [level, items] (level)}
      <section>
        <h3>{level === 0 ? "Start" : `Distance ${level}`}</h3>
        <ul>
          {#each items as step (step.id)}
            {const node = $derived(model.byId.get(step.id))}
            <li>
              <button
                class={["card", { lit: highlight?.nodes.has(step.id) }]}
                aria-pressed={goal === step.id}
                onclick={() => app.setParams({ to: step.id === start ? null : step.id })}
              >
                {#if step.edge}<span class="muted small">{link(step.edge, step.id).replaceAll("_", " ")}</span>{/if}
                <strong>{step.id}</strong>
                {#if node}<KindTag kind={node.kind} /><span class="clip">{summary(node)}</span>{/if}
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
{/if}
