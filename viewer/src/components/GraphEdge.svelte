<script lang="ts">
  import { BaseEdge, type EdgeProps } from "@xyflow/svelte";

  let { id, sourceX, sourceY, targetX, targetY, markerEnd, data }: EdgeProps = $props();
  const { color, dashed, label, opacity, lit, bend, from, to } = $derived(
    data as {
      color: string;
      dashed: boolean;
      label: string;
      opacity: number;
      lit: boolean;
      bend: number;
      from: number;
      to: number;
    },
  );

  // From rim to rim, with the arrow touching the target.
  const line = $derived.by(() => {
    const [dx, dy] = [targetX - sourceX, targetY - sourceY];
    const length = Math.hypot(dx, dy) || 1;
    const middle = {
      x: (sourceX + targetX) / 2 - (dy / length) * bend,
      y: (sourceY + targetY) / 2 + (dx / length) * bend,
    };
    const toward = (x: number, y: number, distance: number) => {
      const reach = Math.hypot(middle.x - x, middle.y - y) || 1;
      const part = Math.min(distance / reach, 1);
      return `${x + (middle.x - x) * part} ${y + (middle.y - y) * part}`;
    };
    return {
      path: `M${toward(sourceX, sourceY, from)} Q${middle.x} ${middle.y} ${toward(targetX, targetY, to + 3)}`,
      x: (middle.x + (sourceX + targetX) / 2) / 2,
      y: (middle.y + (sourceY + targetY) / 2) / 2,
    };
  });
</script>

<g class={["graph-edge", { lit }]} style:opacity>
  <!-- One of the path goes over other nodes, and leaves them within reach of the pointer. -->
  <BaseEdge
    {id}
    path={line.path}
    {markerEnd}
    interactionWidth={lit ? 6 : 12}
    style={`stroke:${color};stroke-width:${lit ? 3 : 1.5};${dashed ? "stroke-dasharray:6 4" : ""}`}
  />
  {#if label}<text class="pointer-events-none fill-muted stroke-surface" stroke-width="0.35em" text-anchor="middle" dominant-baseline="middle" paint-order="stroke" x={line.x} y={line.y}>{label}</text>{/if}
</g>
