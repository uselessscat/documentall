<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { ancestors } from "../lib/bundle";
  import type { ModelNode, Op } from "../lib/types";
  import RefPicker from "./RefPicker.svelte";

  let { model, node, onclose }: { model: Model; node: ModelNode; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let parent = $state(node.parent ?? "");
  let place = $state("end");
  const siblings = $derived(
    (model.byId.get(parent)?.children ?? []).filter((child) => child !== node.id),
  );
  const accepts = (candidate: ModelNode) => {
    const children = model.profile.types[candidate.kind]?.children ?? [];
    return (
      candidate.id !== node.id &&
      (children.includes("*") || children.includes(node.kind)) &&
      !ancestors(model, candidate).includes(node)
    );
  };
  const target = $derived(model.byId.get(parent));
  const valid = $derived(target !== undefined && accepts(target));

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const where: Partial<Op> =
      place === "start" || place === "end" ? { position: place } : { after: place.slice("after:".length) };
    const op = { op: "move", id: node.id, parent, ...where } as Op;
    void app.propose(`Move ${node.id}`, { type: "ops", ops: [op] }, onclose);
  }
</script>

<form class="editor" aria-label={`Move ${node.id}`} onsubmit={submit}>
  <div class="grid">
    <div>
      New parent
      <RefPicker {model} label="New parent" bind:value={parent} {accepts} />
    </div>
    <label>
      Position
      <select bind:value={place}>
        <option value="start">First</option>
        <option value="end">Last</option>
        {#each siblings as sibling (sibling)}<option value={`after:${sibling}`}>After {sibling}</option>{/each}
      </select>
    </label>
  </div>
  <footer class="row">
    <button class="primary" disabled={!valid}>Preview move</button>
    <button type="button" onclick={onclose}>Cancel</button>
  </footer>
</form>
