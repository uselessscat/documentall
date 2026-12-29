<script lang="ts">
  // The card of a type, a folder or a file.
  import type { Snippet } from "svelte";
  import type { Model } from "../../lib/app.svelte";
  import { typeText } from "../../lib/presentation/markdown";
  import { viewHref } from "../../lib/navigation/router";
  import { kindOf, layerOf, pathOf, typeId } from "../../lib/model/ids";
  import type { Element } from "../../lib/model/world";
  import { contentGroups, kindCounts, typeLinks } from "../../lib/presentation/structure";
  import { askedBy, typeChecks } from "../../lib/presentation/checks";
  import type { FieldDef } from "../../lib/model/types";
  import { formats } from "../../lib/presentation/formats/index";
  import Card from "./Card.svelte";
  import CheckRule from "../checks/CheckRule.svelte";
  import LinkGroup from "../ui/LinkGroup.svelte";
  import Location from "../ui/Location.svelte";
  import Part from "./Part.svelte";
  import TypeLink from "../ui/TypeLink.svelte";

  let {
    model,
    element,
    via,
    controls,
  }: { model: Model; element: Element; via?: string | undefined; controls: Snippet } = $props();

  const world = $derived(model.world);
  const isType = $derived(element.layer === "types");
  const name = $derived(isType ? kindOf(element.id) : pathOf(element.id));
  const type = $derived(isType ? model.profile.types[name] : undefined);
  const checks = $derived(isType ? typeChecks(model.profile).filter(({ kind }) => kind === name) : []);
  /** Those that the Checks view has: the type has documents. */
  const answered = $derived(new Set(model.checks.filter(({ type }) => type === name).map(({ check }) => check)));
  const asking = $derived(
    (isType ? askedBy(model.profile, name) : []).map(typeId).filter((id) => world.elements.has(id)),
  );
  const holders = $derived((world.holders.get(element.id) ?? []).filter((id) => layerOf(id) === element.layer));
  const groups = $derived(contentGroups(world, element));
  const links = $derived(isType ? typeLinks(world, element.id) : new Map<string, Set<string>>());
  const byKind = $derived(isType ? [] : kindCounts(model, name));
  const nodes = $derived(isType ? (element.count ?? 0) : byKind.reduce((sum, [, count]) => sum + count, 0));
  const types = $derived(isType ? 0 : (element.count ?? 0) - nodes);
  const some = $derived(
    holders.length + links.size + asking.length + byKind.length > 0 || groups.some(([, ids]) => ids.length > 0),
  );
  const markdown = $derived(isType ? typeText(model.profile, name) : `# ${name}\n`);
  const traits = (field: FieldDef) =>
    [
      field.kind,
      formats.isInitial(field.format) ? "" : field.format,
      field.required ? "required" : "",
      field.many ? "many" : "",
      field.acyclic ? "acyclic" : "",
    ]
      .filter(Boolean)
      .join(" · ");
</script>

<Card {element} name={isType ? name : element.name} copy={name} {markdown} {via} {controls}>
  {#snippet alerts()}
    {#if model.manifest.noncanonical_files.includes(name)}<span class="badge bg-warning-soft text-warning">
        not in canonical format
      </span>{/if}
    {#if element.pending.length > 0}<span class="badge bg-warning-soft text-warning">
        {element.pending.length}
        {element.pending.length === 1 ? "needs" : "need"} attention
      </span>{/if}
  {/snippet}

  <Part title="Identity">
    <dl class="fields">
      {#if type}
        <dt>location</dt>
        <dd>
          {#if type.file}<Location path={holders} file={type.file} />{:else}standard library{/if}
        </dd>
        {#if type.owner}<dt>local to</dt>
          <dd><TypeLink {model} kind={type.owner} /></dd>{/if}
        {#if type.components.length > 0}
          <dt>composed from</dt>
          <dd class="flex flex-wrap gap-x-3 gap-y-1">
            {#each type.components as component (component)}<span><TypeLink {model} kind={component} /></span>{/each}
          </dd>
        {/if}
      {:else}
        <dt>location</dt>
        <dd><Location path={[...holders, element.id]} /></dd>
      {/if}
      <dt>holds</dt>
      <dd>
        {nodes}
        {nodes === 1 ? "node" : "nodes"}{#if types > 0}, {types} {types === 1 ? "type" : "types"}{/if}
      </dd>
    </dl>
  </Part>

  {#if type && Object.keys(type.fields).length > 0}
    <Part title="Fields" open>
      <dl class="fields">
        {#each Object.entries(type.fields) as [key, field] (key)}
          <dt>{key.replaceAll("_", " ")}</dt>
          <dd>
            <div class="text-muted">{traits(field)}</div>
            {#if field.values.length > 0}
              <div class="row">
                {#each field.values as value (value)}<span class="badge">{value}</span>{/each}
              </div>
            {/if}
            {#if field.targets.length > 0}
              <div class="flex flex-wrap gap-x-3 gap-y-1">
                {#each field.targets as target (target)}<span><TypeLink {model} kind={target} /></span>{/each}
              </div>
            {/if}
            {#if field.roles.length > 0}<div class="text-sm">as {field.roles.join(", ").replaceAll("_", " ")}</div>{/if}
          </dd>
        {/each}
      </dl>
    </Part>
  {/if}

  {#if checks.length > 0}
    <Part title="Checks">
      {#snippet brief()}<span class="text-muted">({checks.length})</span>{/snippet}
      {#each checks as item (item.name)}
        <section>
          <h4>
            {#if answered.has(item.name)}
              <a href={viewHref("checks", { check: `${name}.${item.name}` })}>{item.name.replaceAll("_", " ")}</a>
            {:else}{item.name.replaceAll("_", " ")}{/if}
          </h4>
          {#if item.check.message}<p>{item.check.message}</p>{/if}
          <CheckRule {model} {item} />
        </section>
      {/each}
    </Part>
  {/if}

  {#if some}
    <Part title="Links" open>
      <LinkGroup label="part of" ids={holders.slice(-1)} />
      {#each groups as [heading, ids] (heading)}<LinkGroup label={heading} {ids} />{/each}
      {#each links as [label, ids] (label)}<LinkGroup {label} {ids} />{/each}
      <LinkGroup label="asked by" hint="checks that its documents help to meet" ids={asking} />
      {#if byKind.length > 0}
        <div class="relation-group">
          <h4>Nodes by type</h4>
          <ul class="flex flex-wrap items-center gap-x-3 gap-y-0.5 wrap-anywhere">
            {#each byKind as [value, count] (value)}<li>
                <TypeLink {model} kind={value} /> <span class="text-muted">{count}</span>
              </li>{/each}
          </ul>
        </div>
      {/if}
    </Part>
  {/if}
</Card>
