<script module lang="ts">
  import { createContext } from "svelte";

  /** Widest that each name can be: it changes with the zoom, and nodes do not. */
  export const [readWidths, provideWidths] = createContext<() => ReadonlyMap<string, number>>();
</script>

<script lang="ts">
  import { Handle, Position, type NodeProps } from "@xyflow/svelte";
  import { fade } from "svelte/transition";
  import KindTag from "./KindTag.svelte";

  let { id, data }: NodeProps = $props();
  const widths = readWidths();
  const { kind, label, radius, opacity, focus, first, lit } = $derived(
    data as {
      kind: string;
      label: string;
      radius: number;
      opacity: number;
      focus: boolean;
      first: boolean;
      /** Part of the highlighted path. */
      lit: boolean;
    },
  );
</script>

<div
  class={["graph-node", { focus, first, lit }]}
  title={label}
  style:--shown={opacity}
  in:fade|global={{ duration: 250 }}
>
  <Handle type="target" position={Position.Left} />
  <KindTag {kind} plain size={2 * radius} />
  <span class="graph-label" style:max-width={`${widths().get(id) ?? 0}px`}>{label}</span>
  <Handle type="source" position={Position.Right} />
</div>
