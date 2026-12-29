<script lang="ts">
  // The definition of a check: what it asks, when and how much it matters.
  import type { Snippet } from "svelte";
  import type { Model } from "../../lib/app.svelte";
  import { describeCheck, type TypeCheck } from "../../lib/presentation/checks";
  import TypeLink from "../ui/TypeLink.svelte";

  let { model, item, children }: { model: Model; item: TypeCheck; children?: Snippet } = $props();
  const { kind, check } = $derived(item);
</script>

<dl class="fields">
  <dt>Rule</dt>
  <dd>{describeCheck(model.profile, item)}</dd>
  {@render children?.()}
  {#if check.kind === "test"}<dt>Evidence</dt>
    <dd>{check.strategy}{check.optional ? " (optional)" : ""}</dd>{/if}
  <dt>If not met</dt>
  <dd>{check.severity}</dd>
  {#if check.origin !== kind}<dt>Declared by</dt>
    <dd><TypeLink {model} kind={check.origin} /></dd>{/if}
</dl>
