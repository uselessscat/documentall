<script lang="ts">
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
  <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
    {#if result === "copied"}
      <path d="M2.5 8.5 6.5 12.5 13.5 4" />
    {:else if result === "failed"}
      <path d="M4 4 12 12M12 4 4 12" />
    {:else}
      <rect x="5.5" y="5.5" width="8" height="8.5" rx="1.5" /><path d="M10.5 5.5V3.5A1.5 1.5 0 0 0 9 2H4A1.5 1.5 0 0 0 2.5 3.5V9A1.5 1.5 0 0 0 4 10.5H5.5" />
    {/if}
  </svg>
</button>
<span class="visually-hidden" role="status">{result === "idle" ? "" : title}</span>
