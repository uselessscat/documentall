<script lang="ts">
  import { app } from "../lib/app.svelte";
  import type { ModelNode } from "../lib/model/types";

  let { node, compact = false }: { node: ModelNode; compact?: boolean } = $props();

  const chips = $derived(
    node.fields.filter((field) => field.key === "status" || field.key === "priority"),
  );
  const diagnostics = $derived(app.model?.diagnosticsByNode.get(node.id) ?? []);
  const errors = $derived(diagnostics.filter((item) => item.severity === "error").length);
</script>

{#each chips as chip (chip.key)}
  <span class="chip" title={chip.key}>{chip.value}</span>
{/each}
{#if node.flag}
  <span class="chip warn">⚑ {node.flag}</span>
{/if}
{#if node.ack_status !== "ok"}
  <span class="chip warn">ack {node.ack_status}</span>
{:else if !compact && node.needs_ack}
  <span class="chip good">ack ok</span>
{:else if !compact}
  <span class="chip" title="Leaf without incoming references">ack not required</span>
{/if}
{#if node.source_status}
  <span class={["chip", node.source_status === "current" ? "good" : "warn"]}>
    source {node.source_status.replaceAll("_", " ")}
  </span>
{/if}
{#if errors > 0}
  <span class="chip bad">{errors} {errors === 1 ? "error" : "errors"}</span>
{/if}
