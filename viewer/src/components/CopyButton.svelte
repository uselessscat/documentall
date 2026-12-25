<script lang="ts">
  import { Check, Copy, X } from "@lucide/svelte";

  let { text, label }: { text: string; label: string } = $props();

  let result = $state<"idle" | "copied" | "failed">("idle");
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(timer));

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      result = "copied";
    } catch {
      result = "failed";
    }
    clearTimeout(timer);
    timer = setTimeout(() => (result = "idle"), 1400);
  }
  const title = $derived(result === "copied" ? "Copied" : result === "failed" ? "The browser did not allow it" : label);
</script>

<button class={["icon", "mini", result]} aria-label={label} {title} onclick={copy}>
  {#if result === "copied"}
    <Check size={13} aria-hidden="true" />
  {:else if result === "failed"}
    <X size={13} aria-hidden="true" />
  {:else}
    <Copy size={13} aria-hidden="true" />
  {/if}
</button>
<span class="visually-hidden" role="status">{result === "idle" ? "" : title}</span>
