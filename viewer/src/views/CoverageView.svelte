<script lang="ts">
  import type { Model } from "../lib/app.svelte";
  import { kindLabel, shortKind } from "../lib/model/kinds";
  import type { CoverageRule } from "../lib/model/types";
  import DiagnosticList from "../components/DiagnosticList.svelte";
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
<h2>Rules of the profile</h2>
{#each rules as { rule, gaps } (rule.name)}
  <section class="card">
    <div class="row spread">
      <h3>{describe(rule)}</h3>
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

{#if model.attention.diagnostics.length > 0}
  <h2>Findings outside any node</h2>
  <DiagnosticList items={model.attention.diagnostics} />
{/if}
{#if model.attention.files.length > 0}
  <h2>Files not in canonical format</h2>
  <p class="muted"><code>dall fmt --write</code> rewrites them.</p>
  <ul>{#each model.attention.files as file (file)}<li><code>{file}</code></li>{/each}</ul>
{/if}
