<script lang="ts">
  // The card of a type, a folder or a file.
  import type { Snippet } from "svelte";
  import type { Model } from "../lib/app.svelte";
  import { shortKind } from "../lib/model/kinds";
  import { typeText } from "../lib/presentation/markdown";
  import { kindOf, layerOf, pathOf, typeId } from "../lib/model/ids";
  import type { Element } from "../lib/model/world";
  import { contentGroups, kindCounts, rulesAbout, typeLinks } from "../lib/presentation/structure";
  import type { FieldDef } from "../lib/model/types";
  import { formats } from "../lib/presentation/formats/index";
  import Card from "./Card.svelte";
  import RefLink from "./RefLink.svelte";

  let { model, element, via, controls }: { model: Model; element: Element; via?: string | undefined; controls: Snippet } =
    $props();

  const world = $derived(model.world);
  const isType = $derived(element.layer === "types");
  const name = $derived(isType ? kindOf(element.id) : pathOf(element.id));
  const type = $derived(isType ? model.profile.types[name] : undefined);
  const rules = $derived(isType ? rulesAbout(model.profile, name) : []);
  const holders = $derived((world.holders.get(element.id) ?? []).filter((id) => layerOf(id) === element.layer));
  const groups = $derived(contentGroups(world, element));
  const links = $derived(isType ? typeLinks(world, element.id) : new Map<string, Set<string>>());
  const byKind = $derived(isType ? [] : kindCounts(model, name));
  const nodes = $derived(isType ? (element.count ?? 0) : byKind.reduce((sum, [, count]) => sum + count, 0));
  const types = $derived(isType ? 0 : (element.count ?? 0) - nodes);
  const markdown = $derived(isType ? typeText(model.profile, name) : `# ${name}\n`);
  const traits = (field: FieldDef) =>
    [
      field.type,
      formats.isInitial(field.format) ? "" : field.format,
      field.required ? "required" : "",
      field.many ? "many" : "",
      field.acyclic ? "acyclic" : "",
    ]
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
  {#if type?.tests}
    <section>
      <h3>Tests</h3>
      <p>Its nodes are checked with {type.tests.join(", ")}.</p>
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
