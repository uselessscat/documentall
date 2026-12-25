<script lang="ts">
  import { X } from "@lucide/svelte";
  import type { Model } from "../lib/app.svelte";
  import { acceptsTarget, emptyValue, type DraftValue } from "../lib/editing/draft";
  import type { FieldDef } from "../lib/model/types";
  import { formats } from "../lib/presentation/formats/index";
  import RefPicker from "./RefPicker.svelte";

  let {
    model,
    name,
    def,
    values = $bindable(),
    theirs,
    onresolve,
  }: {
    model: Model;
    name: string;
    def: FieldDef;
    values: DraftValue[];
    /** The field also changed on disk: its values there. */
    theirs?: DraftValue[] | undefined;
    onresolve?: (keep: "mine" | "theirs") => void;
  } = $props();

  const title = $derived(name.replaceAll("_", " "));
  const canAdd = $derived(def.many || values.length === 0);
  const inputType = $derived(def.type === "date" ? "date" : "text");
</script>

<fieldset class="field-input">
  <legend>{title}{#if def.required}<span class="required" title="Required"> *</span>{/if}</legend>
  {#each values as item, index (index)}
    {const label = $derived(def.many ? `${title} ${index + 1}` : title)}
    <div class="row">
      {#if def.type === "ref"}
        <RefPicker {model} {label} bind:value={item.value} accepts={(node) => acceptsTarget(model.profile, def, node.kind)} />
        {#if def.roles.length > 0}
          <select aria-label={`${label} role`} bind:value={item.role}>
            <option value="">role…</option>
            {#each def.roles as role (role)}<option value={role}>{role}</option>{/each}
          </select>
        {/if}
      {:else if def.type === "prose"}
        <textarea
          class={{ mono: formats.get(def.format).monospace }}
          aria-label={label}
          rows="6"
          bind:value={item.value}
        ></textarea>
      {:else if def.type === "enum" || def.type === "bool"}
        <select aria-label={label} bind:value={item.value}>
          <option value="">—</option>
          {#each def.type === "bool" ? ["true", "false"] : def.values as value (value)}
            <option {value}>{value}</option>
          {/each}
        </select>
      {:else}
        <input
          aria-label={label}
          type={inputType}
          inputmode={def.type === "number" ? "decimal" : undefined}
          placeholder={def.type === "asset" ? "path inside the project" : def.type === "external" ? "https://…" : undefined}
          bind:value={item.value}
        />
      {/if}
      <button
        type="button"
        class="icon"
        aria-label={`Remove ${label}`}
        title="Remove value"
        onclick={() => (values = values.filter((_, position) => position !== index))}
      >
        <X size={14} aria-hidden="true" />
      </button>
    </div>
  {/each}
  {#if canAdd}
    <button type="button" class="quiet" onclick={() => (values = [...values, emptyValue(def)])}>
      + Add {title}
    </button>
  {/if}
  {#if theirs}
    <div class="conflict" role="alert" aria-label={`${title} also changed on disk`}>
      <p>This field also changed on disk. Yours is above; on disk it is now:</p>
      {#each theirs as item, index (index)}
        <pre>{item.value}{item.role ? ` (${item.role})` : ""}</pre>
      {:else}
        <p class="muted">Empty</p>
      {/each}
      <div class="row">
        <button type="button" onclick={() => onresolve?.("mine")}>Keep mine</button>
        <button type="button" onclick={() => onresolve?.("theirs")}>Use the one on disk</button>
      </div>
    </div>
  {/if}
</fieldset>
