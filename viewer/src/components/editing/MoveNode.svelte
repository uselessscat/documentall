<script lang="ts">
  import { app, type Model } from "../../lib/app.svelte";
  import { canHold, moveOp } from "../../lib/editing/placement";
  import type { NodeForm } from "../../lib/editing/editor.svelte";
  import type { ModelNode } from "../../lib/model/types";
  import RefPicker from "./RefPicker.svelte";

  let { model, form, onclose }: { model: Model; form: NodeForm; onclose: () => void } = $props();

  const node = $derived(form.node);
  const external = $derived(form.external ?? node.external ?? false);
  const parent = $derived(form.parent ?? node.parent ?? "");
  const siblings = $derived((model.byId.get(parent)?.children ?? []).filter((child) => child !== node.id));
  const accepts = (candidate: ModelNode) => canHold(model, candidate, node);
  const target = $derived(model.byId.get(parent));
  const valid = $derived(!form.lost && target !== undefined && accepts(target));

  const build = () => {
    if (!valid) return null;
    const op = moveOp(node.id, parent, form.place, external);
    return { title: `Move ${node.id}`, change: { type: "ops" as const, ops: [op] }, onwritten: onclose };
  };
</script>

<form
  class="editor"
  aria-label={`Move ${node.id}`}
  onsubmit={(event) => {
    event.preventDefault();
    void app.editor.save(build);
  }}
>
  <div class="grid grid-cols-[repeat(auto-fit,minmax(14rem,1fr))] gap-3">
    <div>
      New parent
      <RefPicker {model} label="New parent" bind:value={() => parent, (id) => (form.parent = id)} {accepts} />
    </div>
    <label>
      Position
      <select bind:value={form.place}>
        <option value="start">First</option>
        <option value="end">Last</option>
        {#each siblings as sibling (sibling)}<option value={`after:${sibling}`}>After {sibling}</option>{/each}
      </select>
    </label>
  </div>
  <label class="row">
    <input type="checkbox" checked={external} onchange={(event) => (form.external = event.currentTarget.checked)} />
    Keep as a separate root in {node.file}
  </label>
  <footer class="row">
    <button class="primary" disabled={!valid}>Move here</button>
    <button type="button" disabled={!valid} onclick={() => app.editor.propose(build)}>Preview move</button>
    <button type="button" onclick={onclose}>{form.lost ? "Discard draft" : "Cancel"}</button>
  </footer>
</form>
