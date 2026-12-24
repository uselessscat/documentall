<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { draftOf, fieldOps, missingRequired } from "../lib/edit";
  import type { ModelNode } from "../lib/types";
  import NodeForm from "./NodeForm.svelte";

  let { model, node, onclose }: { model: Model; node: ModelNode; onclose: () => void } = $props();

  const type = $derived(model.profile.types[node.kind]);
  // Snapshot on open: it survives reloads after a conflict, and operations are
  // computed against it so only fields changed here are written.
  // svelte-ignore state_referenced_locally
  const base = type ? draftOf(node, type) : {};
  let draft = $state(structuredClone(base));

  const ops = $derived(type ? fieldOps(node, type, base, $state.snapshot(draft)) : []);
  const missing = $derived(type ? missingRequired(type, draft) : []);
</script>

{#if type}
  <form
    class="editor"
    aria-label={`Edit ${node.id}`}
    onsubmit={(event) => {
      event.preventDefault();
      void app.propose(`Edit ${node.id}`, { type: "ops", ops }, onclose);
    }}
  >
    <NodeForm {model} {type} bind:draft />
    <footer class="row">
      <button class="primary" disabled={ops.length === 0}>Preview changes</button>
      <button type="button" onclick={onclose}>Cancel</button>
      {#if missing.length > 0}
        <span class="muted">Required and empty: {missing.join(", ")}</span>
      {/if}
    </footer>
  </form>
{/if}
