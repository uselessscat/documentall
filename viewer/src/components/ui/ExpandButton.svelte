<script lang="ts">
  import { Maximize2 } from "@lucide/svelte";

  let { label, onclick }: { label: string; onclick: () => void } = $props();
</script>

<button class="icon mini" aria-label={label} title={label} {onclick}>
  <Maximize2 size={13} aria-hidden="true" />
</button>
