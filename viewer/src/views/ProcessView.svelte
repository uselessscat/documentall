<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { isA, kindLabel, summary } from "../lib/bundle";
  import type { ModelNode } from "../lib/types";
  import Badges from "../components/Badges.svelte";
  import FieldValueView from "../components/FieldValueView.svelte";
  import RefLink from "../components/RefLink.svelte";

  let { model }: { model: Model } = $props();

  const processes = $derived(
    model.nodes.filter((node) => isA(model.profile, node.kind, "_std::docs::process")),
  );
  const process = $derived(
    processes.find((node) => node.id === app.route.params.get("id")) ?? processes[0],
  );
  // Children grouped by type, in the order they are written.
  const sections = $derived.by(() => {
    const groups = new Map<string, ModelNode[]>();
    for (const id of process?.children ?? []) {
      const child = model.byId.get(id);
      if (child) groups.set(child.kind, [...(groups.get(child.kind) ?? []), child]);
    }
    return [...groups];
  });
  const dependents = $derived(process ? (model.incoming.get(process.id) ?? []) : []);
  const DETAILS = new Set(["title", "statement"]);
</script>

<h1>Processes</h1>
{#if !process}
  <p class="empty">This model has no process nodes.</p>
{:else}
  <div class="filters">
    <label>
      Process
      <select value={process.id} onchange={(event) => app.setParams({ id: event.currentTarget.value })}>
        {#each processes as option (option.id)}
          <option value={option.id}>{option.id} — {summary(option)}</option>
        {/each}
      </select>
    </label>
  </div>
  <header class="process-head">
    <h2><RefLink id={process.id} label={process.title ?? process.id} /></h2>
    <div class="row"><Badges node={process} /></div>
  </header>
  {#each sections as [kind, nodes] (kind)}
    <section>
      <h3>{kindLabel(model.profile, kind)} ({nodes.length})</h3>
      <ol class="children">
        {#each nodes as node (node.id)}
          <li class="card">
            <div class="row"><RefLink id={node.id} /> <Badges {node} compact /></div>
            <p>{summary(node)}</p>
            <dl class="fields compact">
              {#each node.fields.filter((field) => !DETAILS.has(field.key)) as field, index (index)}
                <dt>{field.key.replaceAll("_", " ")}</dt>
                <dd><FieldValueView {node} {field} /></dd>
              {/each}
            </dl>
          </li>
        {/each}
      </ol>
    </section>
  {:else}
    <p class="empty">This process has no activities, rules or indicators yet.</p>
  {/each}
  {#if dependents.length > 0}
    <section>
      <h3>Referenced by</h3>
      <ul class="rows">
        {#each dependents as relation, index (index)}
          {const source = $derived(model.byId.get(relation.from))}
          <li>
            <RefLink id={relation.from} />
            <span class="muted">{relation.role ?? relation.field}</span>
            <span class="clip">{source ? summary(source) : ""}</span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/if}
