<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel } from "../lib/bundle";
  import { createOps, emptyValue, missingRequired, type Draft } from "../lib/edit";
  import { nodeHref } from "../lib/router";
  import type { ModelNode } from "../lib/types";
  import NodeForm from "./NodeForm.svelte";

  /** With `parent` it creates a child; without it, a new document file. */
  let { model, parent = null, onclose }: { model: Model; parent?: ModelNode | null; onclose: () => void } =
    $props();

  const kinds = $derived.by(() => {
    const types = model.profile.types;
    if (!parent) return Object.keys(types).filter((kind) => !types[kind]?.owner);
    const allowed = types[parent.kind]?.children ?? [];
    return allowed.includes("*") ? Object.keys(types) : allowed;
  });
  let kind = $state("");
  let id = $state("");
  let after = $state("");
  let file = $state("");
  let draft = $state<Draft>({});
  $effect(() => {
    if (!kinds.includes(kind)) kind = kinds[0] ?? "";
  });

  const type = $derived(model.profile.types[kind]);
  const idError = $derived(
    id === ""
      ? "An ID is required"
      : !/^[A-Za-z0-9.-][A-Za-z0-9_.-]*$/.test(id)
        ? "Use letters, digits, dots, dashes and underscores"
        : model.byId.has(id)
          ? `${id} already exists`
          : "",
  );
  const missing = $derived(type ? missingRequired(type, draft) : []);
  const ready = $derived(type && !idError && missing.length === 0 && (parent || file));

  // Offer the required fields right away.
  $effect(() => {
    for (const [name, def] of Object.entries(type?.fields ?? {})) {
      if (def.required && !draft[name]) draft[name] = [emptyValue(def)];
    }
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!type) return;
    const placement = parent ? { parent: parent.id, ...(after ? { after } : {}) } : { file };
    const ops = createOps(kind, id, type, $state.snapshot(draft), placement);
    const created = id;
    void app.propose(`Create ${created}`, { type: "ops", ops }, () => {
      onclose();
      location.hash = nodeHref(created);
    });
  }
</script>

<form class="editor" aria-label={parent ? `Add child to ${parent.id}` : "New document"} onsubmit={submit}>
  <div class="grid">
    <label>
      Type
      <select bind:value={kind}>
        {#each kinds as option (option)}
          <option value={option}>{kindLabel(model.profile, option)} — {option}</option>
        {/each}
      </select>
    </label>
    <label>
      ID
      <input bind:value={id} autocomplete="off" />
    </label>
    {#if parent}
      <label>
        Position
        <select bind:value={after}>
          <option value="">At the end</option>
          {#each parent.children as child (child)}<option value={child}>After {child}</option>{/each}
        </select>
      </label>
    {:else}
      <label>
        File
        <input bind:value={file} placeholder="folder/NAME.dall" autocomplete="off" />
      </label>
    {/if}
  </div>
  {#if type}<NodeForm {model} {type} bind:draft />{/if}
  <footer class="row">
    <button class="primary" disabled={!ready}>Preview creation</button>
    <button type="button" onclick={onclose}>Cancel</button>
    {#if id && idError}
      <span class="muted">{idError}</span>
    {:else if missing.length > 0}
      <span class="muted">Required and empty: {missing.join(", ")}</span>
    {/if}
  </footer>
</form>
