<script lang="ts">
  import { Handle, Position, type NodeProps } from "@xyflow/svelte";
  import type { ActionBoxData } from "../../lib/exploration/boxes";
  import type { BoxActions } from "../../lib/exploration/workspace";

  let { data }: NodeProps = $props();
  const { box, actions } = $derived(data as unknown as { box: ActionBoxData; actions: BoxActions });
</script>

<Handle type="target" position={Position.Left} />
<button
  class="w-56 rounded-md border border-line bg-raised px-2.5 py-1.5 text-left text-sm"
  aria-pressed={box.action === "closed" ? box.open : undefined}
  onclick={() => actions.press(box)}
>
  {box.label} ({box.count})
</button>
