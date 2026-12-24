<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel } from "../lib/bundle";
  import { createOps, emptyValue, missingRequired } from "../lib/edit";
  import { Creation } from "../lib/editing/editor.svelte";
  import type { ModelNode } from "../lib/types";
  import NodeForm from "./NodeForm.svelte";

  /** With `parent` it creates a child; without it, a new document file. */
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

  const kinds = $derived.by(() => {
    const types = model.profile.types;
    if (!parent) return Object.keys(types).filter((kind) => !types[kind]?.owner);
    const allowed = types[parent.kind]?.children ?? [];
    return allowed.includes("*") ? Object.keys(types) : allowed;
  });
  $effect(() => {
    if (!kinds.includes(creation.kind)) creation.kind = kinds[0] ?? "";
  });

  const type = $derived(model.profile.types[creation.kind]);
  const id = $derived(creation.id);
  const idError = $derived(
    id === ""
      ? "An ID is required"
      : !/^[A-Za-z0-9.-][A-Za-z0-9_.-]*$/.test(id)
        ? "Use letters, digits, dots, dashes and underscores"
        : model.byId.has(id)
          ? `${id} already exists`
          : "",
  );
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
    const placement = parent ? { parent: parent.id, ...(after ? { after } : {}) } : { file };
    const ops = createOps(kind, id, type, $state.snapshot(draft), placement);
    return {
      title: `Create ${id}`,
      change: { type: "ops" as const, ops },
      onwritten: onclose,
      next: app.href(id),
    };
  };
</script>

<form class="editor" aria-label={parent ? `Add child to ${parent.id}` : "New document"} onsubmit={(event) => {
    event.preventDefault();
    void app.editor.propose(build);
  }}>
  <div class="grid">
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
          {#each parent.children as child (child)}<option value={child}>After {child}</option>{/each}
        </select>
      </label>
    {:else}
      <label>
        File
        <input bind:value={creation.file} placeholder="folder/NAME.dall" autocomplete="off" />
      </label>
    {/if}
  </div>
  {#if type}<NodeForm {model} {type} bind:draft={creation.draft} />{/if}
  <footer class="row">
    <button class="primary" disabled={!ready}>Preview creation</button>
    <button type="button" onclick={onclose}>{lost ? "Discard draft" : "Cancel"}</button>
    {#if id && idError}
      <span class="muted">{idError}</span>
    {:else if missing.length > 0}
      <span class="muted">Required and empty: {missing.join(", ")}</span>
    {/if}
  </footer>
</form>
