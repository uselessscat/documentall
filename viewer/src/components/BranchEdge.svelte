<script lang="ts">
  import type { EdgeProps } from "@xyflow/svelte";

  // All the lines of a branch turn at the same place, so they read as one.
  let { sourceX, sourceY, targetX, targetY }: EdgeProps = $props();
</script>

<path class="branch-line" d={`M${sourceX} ${sourceY}H${sourceX + 20}V${targetY}H${targetX}`} />
