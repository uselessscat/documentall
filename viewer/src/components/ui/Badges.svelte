<script lang="ts">
  // What the engine warns about a node; nothing when all is well.
  import { app } from "../../lib/app.svelte";
  import type { ModelNode } from "../../lib/model/types";

  let { node }: { node: ModelNode } = $props();

  const diagnostics = $derived(app.model?.diagnosticsByNode.get(node.id) ?? []);
  const errors = $derived(diagnostics.filter((item) => item.severity === "error").length);
</script>

{#if node.flag}
  <span class="badge bg-warning-soft text-warning">⚑ {node.flag}</span>
{/if}
{#if node.ack_status !== "ok"}
  <span class="badge bg-warning-soft text-warning">ack {node.ack_status}</span>
{/if}
{#if errors > 0}
  <span class="badge bg-error-soft text-error">{errors} {errors === 1 ? "error" : "errors"}</span>
{/if}
