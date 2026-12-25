<script lang="ts">
  import { ArrowRight, Circle, Mouse } from "@lucide/svelte";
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
    <span class="mouse" aria-hidden="true">
      <Mouse size={15} strokeWidth={1.5} />
      <Circle class={`pressed ${button}`} size={4} fill="currentColor" strokeWidth={0} />
    </span>
    {text}
  </li>
{/snippet}

<ul class="legend" aria-label="Legend">
  {#each kinds as kind (kind)}<li><KindTag {kind} /></li>{/each}
  {#each lines as [name, { color, dashed }] (name)}
    <li>
      <ArrowRight class={`line ${dashed ? "dashed" : ""}`} size={16} color={color} aria-hidden="true" />
      {name}
    </li>
  {/each}
  {@render mouse("left", "open")}
  {@render mouse("right", "remove")}
</ul>
