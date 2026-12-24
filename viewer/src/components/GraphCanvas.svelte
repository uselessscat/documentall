<script module lang="ts">
  import { computeLayout, type LayoutInput, type Positions } from "../lib/layout";
  import LayoutWorker from "../lib/layout.worker?worker&inline";

  /** Lay out off the main thread; small graphs still work without workers. */
  function layout(input: LayoutInput, signal: AbortSignal): Promise<Positions> {
    return new Promise((resolve) => {
      let worker: Worker;
      try {
        worker = new LayoutWorker();
      } catch {
        resolve(computeLayout(input));
        return;
      }
      const finish = (positions: Positions) => {
        worker.terminate();
        resolve(positions);
      };
      worker.onmessage = (event: MessageEvent<Positions>) => finish(event.data);
      worker.onerror = () => finish(computeLayout(input));
      signal.addEventListener("abort", () => worker.terminate());
      worker.postMessage(input);
    });
  }
</script>

<script lang="ts">
  import { MultiDirectedGraph } from "graphology";
  import Sigma from "sigma";
  import {
    extremityArrow,
    layerDashed,
    sdfCircle,
    sdfDiamond,
    sdfSquare,
    sdfTriangle,
  } from "sigma/rendering";
  import type { Model } from "../lib/app.svelte";
  import { edgeColor } from "../lib/colors";
  import { edgeLabel, type Selection } from "../lib/graph";

  let {
    model,
    selection,
    focus = null,
    highlight = null,
    onnode,
    onedge,
    label,
  }: {
    model: Model;
    selection: Selection;
    /** Node drawn larger, usually the one being read. */
    focus?: string | null;
    /** When set, everything outside it is dimmed. */
    highlight?: { nodes: Set<string>; edges: Set<string> } | null;
    onnode: (id: string) => void;
    onedge: (edge: string) => void;
    label: string;
  } = $props();

  let container: HTMLDivElement;
  let phase = $state<"working" | "ready" | "unavailable">("working");
  const TRANSPARENT = "rgba(0,0,0,0)";
  const DIMMED = "rgba(140,146,158,0.18)";

  function build(positions: Positions, showEdgeLabels: boolean) {
    const graph = new MultiDirectedGraph();
    selection.nodes.forEach((id, index) => {
      const kind = model.byId.get(id)?.kind ?? "";
      const style = model.kindStyles.get(kind);
      const lit = !highlight || highlight.nodes.has(id);
      const [x, y] = positions[index] ?? [0, 0];
      graph.addNode(id, {
        x,
        y,
        label: lit ? id : "",
        size: id === focus ? 11 : 7,
        color: lit ? (style?.color ?? "gray") : DIMMED,
        shape: style?.shape ?? "circle",
      });
    });
    for (const key of selection.edges) {
      const [source, target] = model.graph.extremities(key);
      const attributes = model.graph.getEdgeAttributes(key);
      const lit = !highlight || highlight.edges.has(key);
      const color = lit ? edgeColor(model.edgeTypes, attributes) : DIMMED;
      graph.addEdgeWithKey(key, source, target, {
        color,
        // Containment is solid: its gaps are painted like its dashes.
        gapColor: attributes.type === "contains" ? color : TRANSPARENT,
        size: highlight?.edges.has(key) ? 3 : 1.6,
        label: showEdgeLabels && lit && attributes.type === "ref" ? edgeLabel(attributes) : "",
      });
    }
    return graph;
  }

  function render(positions: Positions): Sigma {
    const css = getComputedStyle(container);
    const text = css.getPropertyValue("--text").trim();
    const surface = css.getPropertyValue("--surface").trim();
    const showEdgeLabels = selection.edges.length <= 40;
    const renderer = new Sigma(build(positions, showEdgeLabels), container, {
      primitives: {
        nodes: { shapes: [sdfCircle(), sdfSquare(), sdfDiamond(), sdfTriangle()] },
        edges: {
          extremities: [extremityArrow()],
          defaultHead: "arrow",
          variables: { gapColor: { type: "color", default: TRANSPARENT } },
          layers: [
            layerDashed({
              dashSize: { value: 6, mode: "pixels" },
              gapSize: { value: 4, mode: "pixels" },
              dashColor: { attribute: "color" },
              gapColor: { attribute: "gapColor" },
            }),
          ],
        },
      },
      styles: {
        nodes: {
          x: { attribute: "x" },
          y: { attribute: "y" },
          size: { attribute: "size" },
          color: { attribute: "color" },
          shape: { attribute: "shape" },
          label: { attribute: "label" },
          labelColor: text,
          labelSize: 12,
          labelVisibility: selection.nodes.length <= 40 ? "visible" : "auto",
          cursor: "pointer",
          backdropVisibility: { whenState: "isHovered", then: "visible", else: "hidden" },
          backdropColor: surface,
        },
        edges: {
          color: { attribute: "color" },
          gapColor: { attribute: "gapColor" },
          size: { attribute: "size" },
          head: "arrow",
          label: { attribute: "label" },
          labelColor: text,
          labelSize: 10,
          cursor: "pointer",
        },
      },
      settings: {
        renderEdgeLabels: showEdgeLabels,
        enableEdgeEvents: true,
        edgePickingPadding: 4,
        itemSizesReference: "screen",
        enableCameraRotation: false,
        gestureTarget: "shared",
        stagePadding: 40,
        autoRescaleContent: "labels",
        allowInvalidContainer: true,
      },
    });
    renderer.on("clickNode", ({ node }) => onnode(node));
    renderer.on("clickEdge", ({ edge }) => onedge(edge));
    return renderer;
  }

  // Positions depend only on the selection, so highlighting never moves nodes.
  let placed = $state.raw<{ selection: Selection; positions: Positions } | null>(null);
  $effect(() => {
    const current = selection;
    const index = new Map(current.nodes.map((id, position) => [id, position]));
    const edges = current.edges.map((key): [number, number] => {
      const [source, target] = model.graph.extremities(key);
      return [index.get(source) ?? 0, index.get(target) ?? 0];
    });
    const abort = new AbortController();
    phase = "working";
    void layout({ nodes: current.nodes, edges }, abort.signal).then((positions) => {
      if (!abort.signal.aborted) placed = { selection: current, positions };
    });
    return () => abort.abort();
  });

  let scheme = $state(0);
  $effect(() => {
    const query = matchMedia("(prefers-color-scheme: dark)");
    const update = () => (scheme += 1);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  });

  $effect(() => {
    void scheme;
    if (placed?.selection !== selection) return;
    let renderer: Sigma;
    try {
      renderer = render(placed.positions);
    } catch (error) {
      console.error(error);
      phase = "unavailable";
      return;
    }
    phase = "ready";
    return () => renderer.kill();
  });
</script>

<div class="graph" data-state={phase} data-nodes={selection.nodes.length} data-edges={selection.edges.length}>
  <div class="graph-stage" bind:this={container} role="img" aria-label={label}></div>
  {#if phase === "working"}
    <p class="graph-message" role="status">Laying out…</p>
  {:else if phase === "unavailable"}
    <p class="graph-message" role="status">
      This browser cannot draw the graph (WebGL 2 is required). The reference lists show the same relations.
    </p>
  {/if}
</div>
