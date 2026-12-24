<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import { edgeColor } from "../lib/presentation/colors";
  import { edgeLabel } from "../lib/model/graph";
  import type { GraphView } from "../lib/exploration/workspace";
  import KindTag from "./KindTag.svelte";

  let { model, view }: { model: Model; view: GraphView } = $props();

  // Only what is on screen, with the marks used there.
  const kinds = $derived([
    ...new Set(view.selection.nodes.map((id) => model.world.graph.getNodeAttribute(id, "kind"))),
  ].sort());
  const lines = $derived.by(() => {
    const found = new Map<string, { color: string; dashed: boolean }>();
    for (const key of view.selection.edges) {
      const attributes = model.world.graph.getEdgeAttributes(key);
      found.set(edgeLabel(attributes), {
        color: edgeColor(model.edgeTypes, attributes),
        dashed: attributes.type === "ref",
      });
    }
    return [...found].sort(([a], [b]) => a.localeCompare(b));
  });
</script>

{#snippet mouse(button: "left" | "right", text: string)}
  <li>
    <svg viewBox="0 0 12 16" width="11" height="15" aria-hidden="true" class="mouse">
      <path class="pressed" d={button === "left" ? "M6 1A5 5 0 0 0 1 6V7H6Z" : "M6 1A5 5 0 0 1 11 6V7H6Z"} />
      <rect x="1" y="1" width="10" height="14" rx="5" />
    </svg>
    {text}
  </li>
{/snippet}

<ul class="legend" aria-label="Legend">
  {#each kinds as kind (kind)}<li><KindTag {kind} /></li>{/each}
  {#each lines as [name, { color, dashed }] (name)}
    <li>
      <svg viewBox="0 0 30 8" width="30" height="8" aria-hidden="true">
        <path d="M0 4H23" stroke={color} stroke-width="1.8" stroke-dasharray={dashed ? "5 3" : undefined} />
        <path d="M22 0.5 30 4 22 7.5Z" fill={color} />
      </svg>
      {name}
    </li>
  {/each}
  {@render mouse("left", "open")}
  {@render mouse("right", "remove")}
</ul>
