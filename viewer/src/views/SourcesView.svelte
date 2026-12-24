<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import type { ModelNode } from "../lib/types";
  import FieldValueView from "../components/FieldValueView.svelte";
  import RefLink from "../components/RefLink.svelte";

  let { model }: { model: Model } = $props();

  const COLUMNS = ["title", "url", "version", "checked_at", "valid_until", "digest", "snapshot"];
  const sources = $derived(model.nodes.filter((node) => node.source_status !== null));
  const usedBy = (node: ModelNode) => [
    ...new Set((model.incoming.get(node.id) ?? []).map((relation) => relation.from)),
  ];
</script>

<h1>Sources</h1>
<p class="muted">Status derived as of {model.manifest.as_of}, without network access.</p>
{#if sources.length === 0}
  <p class="empty">This model declares no external sources.</p>
{:else}
  <div class="table-scroll">
    <table>
      <thead>
        <tr>
          <th>id</th>
          <th>status</th>
          {#each COLUMNS as column (column)}<th>{column.replaceAll("_", " ")}</th>{/each}
          <th>used by</th>
        </tr>
      </thead>
      <tbody>
        {#each sources as node (node.id)}
          <tr>
            <th scope="row"><RefLink id={node.id} /></th>
            <td>
              <span class={["chip", node.source_status === "current" ? "good" : "warn"]}>
                {node.source_status?.replaceAll("_", " ")}
              </span>
            </td>
            {#each COLUMNS as column (column)}
              {const field = $derived(node.fields.find((item) => item.key === column))}
              <td class={{ wrap: column === "digest" }}>{#if field}<FieldValueView {node} {field} />{/if}</td>
            {/each}
            <td>
              {#each usedBy(node) as id, index (id)}{index > 0 ? ", " : ""}<RefLink {id} />{/each}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}
