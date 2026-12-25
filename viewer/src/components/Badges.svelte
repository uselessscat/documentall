<script lang="ts">
  // What the engine warns about a node; nothing when all is well.
  import { app } from "../lib/app.svelte";
  import type { ModelNode } from "../lib/model/types";

  let { node }: { node: ModelNode } = $props();

  const diagnostics = $derived(app.model?.diagnosticsByNode.get(node.id) ?? []);
  const errors = $derived(diagnostics.filter((item) => item.severity === "error").length);
</script>

{#if node.flag}
  <span class="chip warn">⚑ {node.flag}</span>
{/if}
{#if node.ack_status !== "ok"}
  <span class="chip warn">ack {node.ack_status}</span>
{/if}
{#if errors > 0}
  <span class="chip bad">{errors} {errors === 1 ? "error" : "errors"}</span>
{/if}
