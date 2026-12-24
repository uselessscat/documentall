<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { kindLabel } from "../lib/model/kinds";

  /** `plain` keeps only the symbol. */
  let { kind, plain = false, size = 10 }: { kind: string; plain?: boolean; size?: number } = $props();
  const style = $derived(app.model?.kindStyles.get(kind));
</script>

<span class="kind" title={kind}>
  <svg viewBox="0 0 10 10" width={size} height={size} aria-hidden="true" fill={style?.color ?? "gray"}>
    {#if style?.shape === "square"}
      <rect x="1" y="1" width="8" height="8" />
    {:else if style?.shape === "folder"}
      <path d="M0 1.5H4L5 3H10V9H0Z" />
    {:else if style?.shape === "file"}
      <path d="M1.5 0H6L8.5 2.5V10H1.5Z" />
    {:else if style?.shape === "diamond"}
      <path d="M5 0 10 5 5 10 0 5Z" />
    {:else if style?.shape === "triangle"}
      <path d="M5 0.5 10 9.5H0Z" />
    {:else}
      <circle cx="5" cy="5" r="4.5" />
    {/if}
  </svg>
  {#if !plain}{app.model ? kindLabel(app.model.profile, kind) : kind}{/if}
</span>
