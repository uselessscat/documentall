<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import { kindLabel, shortKind } from "../lib/bundle";
  import type { CoverageRule } from "../lib/types";
  import RefLink from "../components/RefLink.svelte";

  let { model }: { model: Model } = $props();

  const rules = $derived(
    model.profile.coverage.map((rule) => ({
      rule,
      gaps: model.gaps.filter((gap) => gap.rule === rule.name),
    })),
  );
  const label = (kind: string | null) => (kind ? kindLabel(model.profile, kind) : "node");

  function describe(rule: CoverageRule): string {
    const when = rule.when_field ? ` with ${rule.when_field} ${rule.when_value ?? "set"}` : "";
    if (rule.kind === "requires_child") {
      return `${label(rule.source_type)}${when} must contain a ${label(rule.child_type)}`;
    }
    if (rule.kind === "requires_ref") {
      return `${label(rule.source_type)}${when} must reference something through ${rule.field}`;
    }
    const from = rule.from_types.map(label).join(" or ");
    return `${label(rule.target_type)}${when} must be referenced${from ? ` from ${from}` : ""}`;
  }
</script>

<h1>Coverage</h1>
<p class="muted">Rules declared by the profile, checked over the whole model.</p>
{#each rules as { rule, gaps } (rule.name)}
  <section class="card">
    <div class="row spread">
      <h2>{describe(rule)}</h2>
      {#if gaps.length === 0}
        <span class="chip good">met</span>
      {:else}
        <span class={["chip", rule.severity === "error" ? "bad" : "warn"]}>
          {gaps.length} {gaps.length === 1 ? "gap" : "gaps"}
        </span>
      {/if}
    </div>
    <p class="muted small"><code>{rule.name}</code></p>
    {#if gaps.length > 0}
      <ul class="rows">
        {#each gaps as gap (gap.source)}
          <li>
            <RefLink id={gap.source} />
            <span>missing {gap.missing.map(shortKind).join(" or ") || gap.field || "relation"}</span>
            <span class="muted path">{gap.file}</span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{:else}
  <p class="empty">This profile declares no coverage rules.</p>
{/each}
