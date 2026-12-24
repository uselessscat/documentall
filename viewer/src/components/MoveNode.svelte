<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { ancestors } from "../lib/bundle";
  import type { NodeForm } from "../lib/editing/editor.svelte";
  import type { ModelNode, Op } from "../lib/types";
  import RefPicker from "./RefPicker.svelte";

  let { model, form, onclose }: { model: Model; form: NodeForm; onclose: () => void } = $props();

  const node = $derived(form.node);
  const parent = $derived(form.parent ?? node.parent ?? "");
  const siblings = $derived(
    (model.byId.get(parent)?.children ?? []).filter((child) => child !== node.id),
  );
  const accepts = (candidate: ModelNode) => {
    const children = model.profile.types[candidate.kind]?.children ?? [];
    return (
      candidate.id !== node.id &&
      (children.includes("*") || children.includes(node.kind)) &&
      !ancestors(model, candidate).some(({ id }) => id === node.id)
    );
  };
  const target = $derived(model.byId.get(parent));
  const valid = $derived(!form.lost && target !== undefined && accepts(target));

  const build = () => {
    if (!valid) return null;
    const { place } = form;
    const where: Partial<Op> =
      place === "start" || place === "end" ? { position: place } : { after: place.slice("after:".length) };
    const op = { op: "move", id: node.id, parent, ...where } as Op;
    return { title: `Move ${node.id}`, change: { type: "ops" as const, ops: [op] }, onwritten: onclose };
  };
</script>

<form class="editor" aria-label={`Move ${node.id}`} onsubmit={(event) => {
    event.preventDefault();
    void app.editor.propose(build);
  }}>
  <div class="grid">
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
  <footer class="row">
    <button class="primary" disabled={!valid}>Preview move</button>
    <button type="button" onclick={onclose}>{form.lost ? "Discard draft" : "Cancel"}</button>
  </footer>
</form>
