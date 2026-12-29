<script lang="ts">
  import { app, type Model } from "../../lib/app.svelte";
  import { viewHref } from "../../lib/navigation/router";
  import type { NodeForm } from "../../lib/editing/editor.svelte";
  import { descendants } from "../../lib/model/nodes";
  import RefLink from "../ui/RefLink.svelte";

  let { model, form, onclose }: { model: Model; form: NodeForm; onclose: () => void } = $props();

  const node = $derived(form.node);

  const removed = $derived(descendants(model, node));
  const deletedFiles = $derived.by(() => {
    const ids = new Set([node.id, ...removed.map((child) => child.id)]);
    const files = new Set([node.file, ...removed.map((child) => child.file)]);
    for (const other of model.byId.values()) {
      if (!ids.has(other.id)) files.delete(other.file);
    }
    return [...files];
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

<form
  class="editor"
  aria-label={`Delete ${node.id}`}
  onsubmit={(event) => {
    event.preventDefault();
    void app.editor.propose(build);
  }}
>
  <p>
    Delete <strong>{node.id}</strong>{#if removed.length > 0}
      and its {removed.length} {removed.length === 1 ? "descendant" : "descendants"}{/if}.
    {#if deletedFiles.length > 0}
      Files to delete: <code>{deletedFiles.join(", ")}</code>.
    {/if}
  </p>
  {#if removed.length > 0}
    <details>
      <summary>Also removed ({removed.length})</summary>
      <p>
        {#each removed as child, index (child.id)}{index > 0 ? ", " : ""}<RefLink id={child.id} />{/each}
      </p>
    </details>
  {/if}
  <p class="text-sm text-muted">
    References to a deleted node must be removed or deleted in the same change; otherwise the engine rejects the
    deletion without writing.
  </p>
  <footer class="row">
    <button class="primary">Preview deletion</button>
    <button type="button" onclick={onclose}>Cancel</button>
  </footer>
</form>
