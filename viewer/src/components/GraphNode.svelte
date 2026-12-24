<script lang="ts">
  import { Handle, Position, type NodeProps } from "@xyflow/svelte";
  import { fade } from "svelte/transition";
  import KindTag from "./KindTag.svelte";

  let { data }: NodeProps = $props();
  const { kind, label, radius, opacity, focus, named } = $derived(
    data as { kind: string; label: string; radius: number; opacity: number; focus: boolean; named: boolean },
  );
</script>

<div class={["graph-node", { focus, named }]} title={label} style:opacity in:fade|global={{ duration: 250 }}>
  <Handle type="target" position={Position.Left} />
  <KindTag {kind} plain size={2 * radius} />
  <span class="graph-label">{label}</span>
  <Handle type="source" position={Position.Right} />
</div>
