<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { viewHref } from "../lib/router";
  import type { NodeForm } from "../lib/editing/editor.svelte";
  import type { ModelNode } from "../lib/types";
  import RefLink from "./RefLink.svelte";

  let { model, form, onclose }: { model: Model; form: NodeForm; onclose: () => void } = $props();

  const node = $derived(form.node);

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

  const build = () => {
    if (form.lost) return null;
    return {
      title: `Delete ${node.id}`,
      change: { type: "ops" as const, ops: [{ op: "delete" as const, id: node.id }] },
      onwritten: onclose,
      next: node.parent ? app.href(node.parent) : viewHref("explore"),
    };
  };
</script>

<form class="editor" aria-label={`Delete ${node.id}`} onsubmit={(event) => {
    event.preventDefault();
    void app.editor.propose(build);
  }}>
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
