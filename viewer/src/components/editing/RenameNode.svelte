<script lang="ts">
  import { app } from "../../lib/app.svelte";
  import type { NodeForm } from "../../lib/editing/editor.svelte";

  let { form, onclose }: { form: NodeForm; onclose: () => void } = $props();

  const node = $derived(form.node);
  const id = $derived(form.id ?? node.id);
  const next = $derived(id.trim());
  const ready = $derived(!form.lost && next !== "" && next !== node.id);

  const build = () => {
    if (!ready) return null;
    return {
      title: `Rename ${node.id} to ${next}`,
      change: { type: "ops" as const, ops: [{ op: "rename" as const, id: node.id, new_id: next }] },
      onwritten: onclose,
      next: app.href(next),
    };
  };
</script>

<form
  class="editor"
  aria-label={`Rename ${node.id}`}
  onsubmit={(event) => {
    event.preventDefault();
    void app.editor.propose(build);
  }}
>
  <label>New ID <input bind:value={() => id, (typed) => (form.id = typed)} autocomplete="off" /></label>
  <p class="text-sm text-muted">References and mentions follow the new ID. What is written as code does not.</p>
  <footer class="row">
    <button class="primary" disabled={!ready}>Preview rename</button>
    <button type="button" onclick={onclose}>{form.lost ? "Discard draft" : "Cancel"}</button>
  </footer>
</form>
