<script lang="ts">
  import type { Model } from "../../lib/app.svelte";
  import type { ModelNode } from "../../lib/model/types";
  import { backlinks, references } from "../../lib/presentation/node";
  import LinkGroup from "../ui/LinkGroup.svelte";
  import Part from "./Part.svelte";

  let { node, model }: { node: ModelNode; model: Model } = $props();

  const outgoing = $derived(references(model, node.id));
  const incoming = $derived(backlinks(model, node.id));
  const mentions = $derived(new Set((model.mentionedBy.get(node.id) ?? []).map((mention) => mention.from)));
  const parent = $derived(node.parent && model.byId.has(node.parent) ? [node.parent] : []);
  const some = $derived(outgoing.length + incoming.length + mentions.size + parent.length + node.children.length > 0);
</script>

{#if some}
  <Part title="Links" open>
    <LinkGroup label="part of" ids={parent} />
    {#if outgoing.length > 0}
      <div class="flex flex-col gap-3" data-testid="outgoing">
        {#each outgoing as group (group.label + group.hint)}<LinkGroup {...group} />{/each}
      </div>
    {/if}
    {#if incoming.length > 0 || mentions.size > 0}
      <div class="flex flex-col gap-3" data-testid="incoming">
        {#each incoming as group (group.label + group.hint)}<LinkGroup {...group} />{/each}
        <LinkGroup label="mentioned in" hint="free text" ids={mentions} />
      </div>
    {/if}
    <LinkGroup label="contains" ids={node.children} />
  </Part>
{/if}
