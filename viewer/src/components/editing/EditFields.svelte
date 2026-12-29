<script lang="ts">
  import { app, type Model } from "../../lib/app.svelte";
  import { fieldOps, missingRequired, type DraftValue } from "../../lib/editing/draft";
  import type { NodeForm as Form } from "../../lib/editing/editor.svelte";
  import NodeForm from "./NodeForm.svelte";

  let { model, form, onclose }: { model: Model; form: Form; onclose: () => void } = $props();

  const type = $derived(model.profile.types[form.node.type]);
  // Only what was changed here is written: the rest follows the disk.
  const ops = $derived(type ? fieldOps(form.node, type, form.base, $state.snapshot(form.draft)) : []);
  const ready = $derived(!form.lost && !form.undecided && ops.length > 0);
  const missing = $derived(type ? missingRequired(type, form.draft) : []);
  // Changed here, while the type was losing the field.
  const homeless = $derived(Object.keys(form.conflicts).filter((field) => !type?.fields[field]));
  const text = (values: DraftValue[] = []) => values.map(({ value }) => value).join(", ");

  const build = () => {
    if (!ready) return null;
    return { title: `Edit ${form.node.id}`, change: { type: "ops" as const, ops }, onwritten: onclose };
  };
</script>

{#if type}
  <form
    class="editor"
    aria-label={`Edit ${form.node.id}`}
    onsubmit={(event) => {
      event.preventDefault();
      void app.editor.save(build);
    }}
  >
    <NodeForm
      {model}
      {type}
      bind:draft={form.draft}
      conflicts={form.conflicts}
      onresolve={(field, keep) => form.resolve(field, keep)}
    />
    {#each homeless as field (field)}
      <p class="rounded-md bg-error-soft px-3.5 py-2.5" role="alert">
        This type no longer has the field {field}. You wrote: {text(form.draft[field])}
        <button type="button" onclick={() => form.resolve(field, "theirs")}>Discard it</button>
      </p>
    {/each}
    <footer class="row">
      <button class="primary" disabled={!ready}>Save</button>
      <button type="button" disabled={!ready} onclick={() => app.editor.propose(build)}>Preview changes</button>
      <button type="button" onclick={onclose}>{form.lost ? "Discard draft" : "Cancel"}</button>
      {#if form.undecided}
        <span class="text-muted">Decide first what to keep in: {Object.keys(form.conflicts).join(", ")}</span>
      {:else if missing.length > 0}
        <span class="text-muted">Required and empty: {missing.join(", ")}</span>
      {/if}
    </footer>
  </form>
{/if}
