<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { nodeHref, viewHref } from "../lib/router";
  import type { ModelNode } from "../lib/types";
  import RefLink from "./RefLink.svelte";

  let { model, node, onclose }: { model: Model; node: ModelNode; onclose: () => void } = $props();

  const removed = $derived.by(() => {
    const out: ModelNode[] = [];
    const pending = [...node.children];
    while (pending.length > 0) {
      const id = pending.shift();
      if (!id) continue;
      const child = model.byId.get(id);
      if (!child) continue;
      out.push(child);
      pending.unshift(...child.children);
    }
    return out;
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const destination = node.parent ? nodeHref(node.parent) : viewHref("cards");
    void app.propose(
      `Delete ${node.id}`,
      { type: "ops", ops: [{ op: "delete", id: node.id }] },
      () => {
        onclose();
        location.hash = destination;
      },
    );
  }
</script>

<form class="editor" aria-label={`Delete ${node.id}`} onsubmit={submit}>
  <p>
    Delete <strong>{node.id}</strong>{#if removed.length > 0}
      and its {removed.length} {removed.length === 1 ? "descendant" : "descendants"}{/if}{#if !node.parent}
      and its document file <code>{node.file}</code>{/if}.
  </p>
  {#if removed.length > 0}
    <details>
      <summary>Also removed ({removed.length})</summary>
      <p>
        {#each removed as child, index (child.id)}{index > 0 ? ", " : ""}<RefLink id={child.id} />{/each}
      </p>
    </details>
  {/if}
  <p class="muted small">
    References to a deleted node must be removed or deleted in the same change; otherwise the engine rejects the
    deletion without writing.
  </p>
  <footer class="row">
    <button class="primary">Preview deletion</button>
    <button type="button" onclick={onclose}>Cancel</button>
  </footer>
</form>
