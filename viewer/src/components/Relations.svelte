<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import { summary } from "../lib/model/nodes";
  import type { ModelNode } from "../lib/model/types";
  import { backlinks, references, type RelationGroup } from "../lib/presentation/node";
  import RefLink from "./RefLink.svelte";

  let { node, model }: { node: ModelNode; model: Model } = $props();

  const outgoing = $derived(references(model, node.id));
  const incoming = $derived(backlinks(model, node.id));
  const mentions = $derived([
    ...new Set((model.mentionedBy.get(node.id) ?? []).map((mention) => mention.from)),
  ]);
</script>

{#snippet list(groups: RelationGroup[])}
  {#each groups as { label, hint, ids } (label + hint)}
    <div class="relation-group">
      <h4>{label.replaceAll("_", " ")} {#if hint}<span class="muted">{hint}</span>{/if}</h4>
      <ul>
        {#each ids as id, index (index)}
          {const target = $derived(model.byId.get(id))}
          <li>
            <RefLink {id} />
            <span class="muted clip">{target ? summary(target) : ""}</span>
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
