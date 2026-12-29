<script lang="ts">
  // One field of a node over all the space of the cards.
  import { X } from "@lucide/svelte";
  import { setContext, tick } from "svelte";
  import type { FieldValue, ModelNode } from "../../lib/model/types";
  import CopyButton from "../ui/CopyButton.svelte";
  import FieldValueView from "./FieldValueView.svelte";
  import KindTag from "../ui/KindTag.svelte";

  let { node, field, values, onclose }: { node: ModelNode; field: string; values: FieldValue[]; onclose: () => void } =
    $props();

  const name = $derived(field.replaceAll("_", " "));
  // What its links open hangs from the card, as from the card itself.
  setContext("card", () => node.id);

  let reader: HTMLElement;
  let opener: Element | null = null;
  $effect(() => {
    opener = document.activeElement;
    reader.focus({ preventScroll: true });
  });

  async function close() {
    onclose();
    await tick();
    if (opener instanceof HTMLElement) opener.focus({ preventScroll: true });
  }
</script>

<div
  class="reader absolute inset-0 z-6 flex flex-col bg-surface outline-none"
  role="dialog"
  aria-label={`${node.id}: ${name}`}
  tabindex="-1"
  bind:this={reader}
  onkeydown={(event) => {
    if (event.key === "Escape") void close();
  }}
>
  <header class="flex items-center justify-between gap-2 border-b border-line py-2 pr-2.5 pl-4">
    <div class="row">
      <KindTag kind={node.type} />
      <strong class="id">{node.id}</strong>
      <span class="text-muted">{name}</span>
      <CopyButton text={values.map((value) => value.value).join("\n")} label={`Copy ${name}`} />
    </div>
    <button class="icon" aria-label={`Close ${name}`} title="Close" onclick={close}>
      <X size={14} aria-hidden="true" />
    </button>
  </header>
  <div class="body min-h-0 flex-1 overflow-auto p-6 pt-4 wrap-anywhere">
    {#each values as value, index (index)}
      <div><FieldValueView {node} field={value} /></div>
    {/each}
  </div>
</div>
