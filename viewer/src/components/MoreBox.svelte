<script lang="ts">
  import { Handle, Position, type NodeProps } from "@xyflow/svelte";
  import type { MoreBoxData } from "../lib/exploration/boxes";
  import type { BoxActions } from "../lib/exploration/workspace";

  let { data }: NodeProps = $props();
  const { box, actions } = $derived(data as unknown as { box: MoreBoxData; actions: BoxActions });
</script>

<Handle type="target" position={Position.Left} />
<button onclick={() => actions.more(box)}>Show more ({box.left})</button>
