<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import { summary } from "../lib/bundle";
  import type { ModelNode } from "../lib/types";
  import Badges from "../components/Badges.svelte";
  import DiagnosticList from "../components/DiagnosticList.svelte";
  import KindTag from "../components/KindTag.svelte";
  import RefLink from "../components/RefLink.svelte";

  let { model }: { model: Model } = $props();
  const items = $derived(model.attention);
</script>

{#snippet group(title: string, hint: string, nodes: ModelNode[])}
  {#if nodes.length > 0}
    <section>
      <h2>{title} ({nodes.length})</h2>
      <p class="muted">{hint}</p>
      <ul class="rows">
        {#each nodes as node (node.id)}
          <li>
            <RefLink id={node.id} />
            <KindTag kind={node.kind} />
            <span class="clip">{summary(node)}</span>
            <Badges {node} compact />
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

<h1>Needs attention</h1>
{#if items.total === 0}
  <p class="empty">Nothing pending: no flags, acknowledgements, sources, gaps or diagnostics to review.</p>
{/if}
{@render group("Flagged", "Marked for review by a person or an agent.", items.flagged)}
{@render group(
  "Outdated acknowledgement",
  "The content, a child or a reference changed after it was last read.",
  items.stale,
)}
{@render group("Never acknowledged", "Other nodes depend on these and nobody has recorded reading them.", items.missing)}
{@render group("Sources", "Expired, changed or incomplete external sources.", items.sources)}
{#if items.gaps.length > 0}
  <section>
    <h2>Coverage gaps ({items.gaps.length})</h2>
    <ul class="rows">
      {#each items.gaps as gap, index (index)}
        <li><RefLink id={gap.source} /> <span>{gap.message}</span></li>
      {/each}
    </ul>
  </section>
{/if}
{#if items.diagnostics.length > 0}
  <section>
    <h2>Diagnostics ({items.diagnostics.length})</h2>
    <DiagnosticList items={items.diagnostics} />
  </section>
{/if}
{#if items.files.length > 0}
  <section>
    <h2>Not in canonical format ({items.files.length})</h2>
    <p class="muted">Run <code>dall fmt --write</code> to rewrite them.</p>
    <ul class="rows">
      {#each items.files as file (file)}<li><code>{file}</code></li>{/each}
    </ul>
  </section>
{/if}
