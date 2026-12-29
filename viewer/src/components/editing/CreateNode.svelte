<script lang="ts">
  import { app, type Model } from "../../lib/app.svelte";
  import { kindLabel } from "../../lib/model/kinds";
  import { createOp, emptyValue, missingRequired } from "../../lib/editing/draft";
  import { creatableKinds, idProblem } from "../../lib/editing/placement";
  import { Creation } from "../../lib/editing/editor.svelte";
  import type { ModelNode } from "../../lib/model/types";
  import NodeForm from "./NodeForm.svelte";

  /** With `parent` it creates a child; without it, a physical root. */
  let {
    model,
    creation = new Creation(),
    parent = null,
    lost = false,
    onclose,
  }: {
    model: Model;
    /** What was typed so far. */
    creation?: Creation;
    parent?: ModelNode | null;
    /** The parent is no longer in the model. */
    lost?: boolean;
    onclose: () => void;
  } = $props();

  const kinds = $derived(creatableKinds(model.profile, parent));
  $effect(() => {
    if (!kinds.includes(creation.kind)) creation.kind = kinds[0] ?? "";
  });

  const type = $derived(model.profile.types[creation.kind]);
  const id = $derived(creation.id);
  const idError = $derived(idProblem(model, id));
  const missing = $derived(type ? missingRequired(type, creation.draft) : []);
  const ready = $derived(type && !idError && missing.length === 0 && (parent ? !lost : creation.file));

  // Offer the required fields right away.
  $effect(() => {
    for (const [name, def] of Object.entries(type?.fields ?? {})) {
      if (def.required && !creation.draft[name]) creation.draft[name] = [emptyValue(def)];
    }
  });

  const build = () => {
    if (!type || !ready) return null;
    const { kind, after, file, draft } = creation;
    const placement = parent
      ? { parent: parent.id, ...(after === ":start" ? { position: "start" as const } : after ? { after } : {}) }
      : { file };
    const ops = [createOp(kind, id, type, $state.snapshot(draft), placement)];
    return {
      title: `Create ${id}`,
      change: { type: "ops" as const, ops },
      onwritten: onclose,
      next: app.href(id),
    };
  };
</script>

<form
  class="editor"
  aria-label={parent ? `Add child to ${parent.id}` : "New document"}
  onsubmit={(event) => {
    event.preventDefault();
    void app.editor.save(build);
  }}
>
  <div class="grid grid-cols-[repeat(auto-fit,minmax(14rem,1fr))] gap-3">
    <label>
      Type
      <select bind:value={creation.kind}>
        {#each kinds as option (option)}
          <option value={option}>{kindLabel(model.profile, option)} — {option}</option>
        {/each}
      </select>
    </label>
    <label>
      ID
      <input bind:value={creation.id} autocomplete="off" />
    </label>
    {#if parent}
      <label>
        Position
        <select bind:value={creation.after}>
          <option value="">At the end</option>
          <option value=":start">First</option>
          {#each parent.children as child (child)}<option value={child}>After {child}</option>{/each}
        </select>
      </label>
    {:else}
      <label>
        File
        <input bind:value={creation.file} placeholder="folder/NAME" autocomplete="off" />
      </label>
    {/if}
  </div>
  {#if type}<NodeForm {model} {type} bind:draft={creation.draft} />{/if}
  <footer class="row">
    <button class="primary" disabled={!ready}>Create</button>
    <button type="button" disabled={!ready} onclick={() => app.editor.propose(build)}>Preview creation</button>
    <button type="button" onclick={onclose}>{lost ? "Discard draft" : "Cancel"}</button>
    {#if id && idError}
      <span class="text-muted">{idError}</span>
    {:else if missing.length > 0}
      <span class="text-muted">Required and empty: {missing.join(", ")}</span>
    {/if}
  </footer>
</form>
