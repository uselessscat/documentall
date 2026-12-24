<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel, summary } from "../lib/bundle";
  import type { ModelNode, Relation } from "../lib/types";
  import RefLink from "./RefLink.svelte";

  let { node, model }: { node: ModelNode; model: Model } = $props();

  interface Group {
    label: string;
    hint: string;
    ids: string[];
  }

  function group(relations: Relation[], describe: (relation: Relation) => Omit<Group, "ids">, end: "from" | "to") {
    const groups = new Map<string, Group>();
    for (const relation of relations) {
      const { label, hint } = describe(relation);
      const key = JSON.stringify([label, hint]);
      const current = groups.get(key) ?? { label, hint, ids: [] };
      current.ids.push(relation[end]);
      groups.set(key, current);
    }
    return [...groups.values()].sort((a, b) => a.label.localeCompare(b.label));
  }

  const written = (relation: Relation) =>
    relation.role ? `${relation.field} as ${relation.role}` : relation.field;
  const outgoing = $derived(
    group(
      model.outgoing.get(node.id) ?? [],
      (relation) => ({ label: relation.role ?? relation.field, hint: relation.role ? relation.field : "" }),
      "to",
    ),
  );
  const incoming = $derived(
    group(
      model.incoming.get(node.id) ?? [],
      (relation) => {
        const kind = model.byId.get(relation.from)?.kind ?? "";
        const from = kindLabel(model.profile, kind);
        return relation.inverse_role
          ? { label: relation.inverse_role, hint: `${from} · ${written(relation)}` }
          : { label: `${written(relation)} (incoming)`, hint: from };
      },
      "from",
    ),
  );
  const mentions = $derived([
    ...new Set((model.mentionedBy.get(node.id) ?? []).map((mention) => mention.from)),
  ]);
</script>

{#snippet list(groups: Group[])}
  {#each groups as { label, hint, ids } (label + hint)}
    <div class="relation-group">
      <h4>{label.replaceAll("_", " ")} {#if hint}<span class="muted">{hint}</span>{/if}</h4>
      <ul>
        {#each ids as id, index (index)}
          {const target = $derived(model.byId.get(id))}
          <li>
            <RefLink {id} />
            <span class="muted clip">{target ? summary(target) : ""}</span>
            <button class="icon" title="Open beside" aria-label={`Open ${id} beside`} onclick={() => app.openBeside(id)}>⧉</button>
          </li>
        {/each}
      </ul>
    </div>
  {/each}
{/snippet}

{#if outgoing.length > 0}
  <section data-testid="outgoing">
    <h3>References</h3>
    {@render list(outgoing)}
  </section>
{/if}
{#if incoming.length > 0 || mentions.length > 0}
  <section data-testid="incoming">
    <h3>Backlinks</h3>
    {@render list(incoming)}
    {#if mentions.length > 0}
      {@render list([{ label: "mentioned in", hint: "free text", ids: mentions }])}
    {/if}
  </section>
{/if}
