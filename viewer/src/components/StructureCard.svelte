<script lang="ts">
  // The card of a type, a folder or a file.
  import type { Snippet } from "svelte";
  import type { Model } from "../lib/app.svelte";
  import { shortKind, typeText } from "../lib/bundle";
  import { FILE, FOLDER, kindOf, layerOf, pathOf, typeId, type Element } from "../lib/elements";
  import { edgeLabel } from "../lib/graph";
  import type { FieldDef } from "../lib/types";
  import Card from "./Card.svelte";
  import RefLink from "./RefLink.svelte";

  let { model, element, via, controls }: { model: Model; element: Element; via?: string | undefined; controls: Snippet } =
    $props();

  const world = $derived(model.world);
  const isType = $derived(element.layer === "types");
  const name = $derived(isType ? kindOf(element.id) : pathOf(element.id));
  const type = $derived(isType ? model.profile.types[name] : undefined);
  const rules = $derived(
    isType
      ? model.profile.coverage.filter((rule) =>
          [rule.source_type, rule.target_type, rule.child_type, ...rule.from_types].includes(name),
        )
      : [],
  );
  const holders = $derived((world.holders.get(element.id) ?? []).filter((id) => layerOf(id) === element.layer));
  const own = $derived(world.contents.get(element.id) ?? []);
  const kindOfElement = (id: string) => world.elements.get(id)?.kind;
  /** What it holds, except the instances of a type: those are its boxes. */
  const groups = $derived.by((): [string, string[]][] => {
    if (isType) return [["Subtypes", own.filter((id) => layerOf(id) === "types")]];
    if (element.kind === FILE) {
      return [
        ["Types defined here", own.filter((id) => layerOf(id) === "types")],
        ["Nodes defined here", own.filter((id) => layerOf(id) === "nodes")],
      ];
    }
    return [
      ["Folders", own.filter((id) => kindOfElement(id) === FOLDER)],
      ["Files", own.filter((id) => kindOfElement(id) === FILE)],
    ];
  });

  /** Other types it is linked to, by the name of the link. */
  const links = $derived.by(() => {
    const groups = new Map<string, Set<string>>();
    if (!isType) return groups;
    world.graph.forEachEdge(element.id, (_key, attributes, source, target) => {
      if (attributes.type === "contains") return;
      const label = source === element.id ? `${edgeLabel(attributes)} →` : `← ${edgeLabel(attributes)}`;
      groups.set(label, (groups.get(label) ?? new Set()).add(source === element.id ? target : source));
    });
    return new Map([...groups].sort(([a], [b]) => a.localeCompare(b)));
  });
  const byKind = $derived.by(() => {
    if (isType) return [];
    const counts = new Map<string, number>();
    for (const node of model.nodes) {
      if (node.file === name || node.file.startsWith(`${name}/`)) counts.set(node.kind, (counts.get(node.kind) ?? 0) + 1);
    }
    return [...counts].sort((a, b) => b[1] - a[1]);
  });
  const nodes = $derived(isType ? (element.count ?? 0) : byKind.reduce((sum, [, count]) => sum + count, 0));
  const types = $derived(isType ? 0 : (element.count ?? 0) - nodes);
  const markdown = $derived(isType ? typeText(model.profile, name) : `# ${name}\n`);
  const traits = (field: FieldDef) =>
    [field.type, field.required ? "required" : "", field.many ? "many" : "", field.acyclic ? "acyclic" : ""]
      .filter(Boolean)
      .join(" · ");
</script>

{#snippet kind(value: string)}
  {#if value === "*"}any type{:else if world.elements.has(typeId(value))}<RefLink id={typeId(value)} />{:else}<code>{shortKind(value)}</code>{/if}
{/snippet}

<Card {element} {name} title={element.name} {markdown} path={holders} file={type?.file ?? ""} {via} {controls}>
  {#snippet badges()}
    {#if nodes > 0 || isType}<span class="chip">{nodes} {nodes === 1 ? "node" : "nodes"}</span>{/if}
    {#if types > 0}<span class="chip">{types} {types === 1 ? "type" : "types"}</span>{/if}
    {#if model.manifest.noncanonical_files.includes(name)}<span class="chip warn">not in canonical format</span>{/if}
    {#if element.pending.length > 0}<span class="chip warn">{element.pending.length} need attention</span>{/if}
  {/snippet}

  {#if type}
    {#if type.components.length > 0}
      <p>Composed from {#each type.components as component, index (component)}{index > 0 ? ", " : ""}{@render kind(component)}{/each}</p>
    {/if}
    <section>
      <h3>Fields</h3>
      <dl class="fields">
        {#each Object.entries(type.fields) as [key, field] (key)}
          <dt>{key.replaceAll("_", " ")}</dt>
          <dd>
            <div class="muted">{traits(field)}</div>
            {#if field.values.length > 0}
              <div class="row">{#each field.values as value (value)}<span class="chip">{value}</span>{/each}</div>
            {/if}
            {#if field.targets.length > 0}
              <div class="options">{#each field.targets as target (target)}<span>{@render kind(target)}</span>{/each}</div>
            {/if}
            {#if field.roles.length > 0}<div class="small">as {field.roles.join(", ").replaceAll("_", " ")}</div>{/if}
          </dd>
        {:else}
          <dd class="muted">It declares no fields.</dd>
        {/each}
      </dl>
    </section>
  {/if}
  {#if rules.length > 0}
    <section>
      <h3>Coverage rules</h3>
      <ul>{#each rules as rule (rule.name)}<li>{rule.message ?? shortKind(rule.name)}</li>{/each}</ul>
    </section>
  {/if}
  {#if links.size > 0}
    <section>
      <h3>Links with other types</h3>
      <dl class="fields">
        {#each links as [label, ids] (label)}
          <dt>{label}</dt>
          <dd class="options">{#each ids as id (id)}<span><RefLink {id} /></span>{/each}</dd>
        {/each}
      </dl>
    </section>
  {/if}
  {#each groups as [heading, ids] (heading)}
    {#if ids.length > 0}
      <section>
        <h3>{heading}</h3>
        <p class="options">{#each ids as id (id)}<span><RefLink {id} /></span>{/each}</p>
      </section>
    {/if}
  {/each}
  {#if byKind.length > 0}
    <section>
      <h3>Nodes by type</h3>
      <dl class="fields">
        {#each byKind as [value, count] (value)}<dt>{@render kind(value)}</dt><dd>{count}</dd>{/each}
      </dl>
    </section>
  {/if}
</Card>
