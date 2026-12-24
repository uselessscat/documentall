<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { nodeHref } from "../lib/router";
  import type { ModelNode } from "../lib/types";

  let { node, onclose }: { node: ModelNode; onclose: () => void } = $props();
  // svelte-ignore state_referenced_locally
  let id = $state(node.id);

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const next = id.trim();
    void app.propose(
      `Rename ${node.id} to ${next}`,
      { type: "ops", ops: [{ op: "rename", id: node.id, new_id: next }] },
      () => {
        onclose();
        location.hash = nodeHref(next);
      },
    );
  }
</script>

<form class="editor" aria-label={`Rename ${node.id}`} onsubmit={submit}>
  <label>New ID <input bind:value={id} autocomplete="off" /></label>
  <p class="muted small">Typed references are re-pointed. Free-text mentions are not.</p>
  <footer class="row">
    <button class="primary" disabled={id.trim() === "" || id.trim() === node.id}>Preview rename</button>
    <button type="button" onclick={onclose}>Cancel</button>
  </footer>
</form>
