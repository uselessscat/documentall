<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { kindLabel } from "../lib/bundle";

  let { kind }: { kind: string } = $props();
  const style = $derived(app.model?.kindStyles.get(kind));
</script>

<span class="kind" title={kind}>
  <svg viewBox="0 0 10 10" width="10" height="10" aria-hidden="true" fill={style?.color ?? "gray"}>
    {#if style?.shape === "square"}
      <rect x="1" y="1" width="8" height="8" />
    {:else if style?.shape === "diamond"}
      <path d="M5 0 10 5 5 10 0 5Z" />
    {:else if style?.shape === "triangle"}
      <path d="M5 0.5 10 9.5H0Z" />
    {:else}
      <circle cx="5" cy="5" r="4.5" />
    {/if}
  </svg>
  {app.model ? kindLabel(app.model.profile, kind) : kind}
</span>
