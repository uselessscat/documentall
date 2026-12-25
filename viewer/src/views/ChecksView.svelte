<script lang="ts">
  import { Check, X } from "@lucide/svelte";
  import type { Model } from "../lib/app.svelte";
  import { kindLabel } from "../lib/model/kinds";
  import { typeId } from "../lib/model/ids";
  import { checkResults } from "../lib/presentation/checks";
  import DiagnosticList from "../components/DiagnosticList.svelte";
  import RefLink from "../components/RefLink.svelte";

  let { model }: { model: Model } = $props();

  /** Links shown at once below a red check; the rest unfold. */
  const SHOWN = 12;
  const types = $derived(checkResults(model));
</script>

{#snippet references(list: (typeof types)[number]["checks"][number]["failures"])}
  {#each list as { id, reason } (id)}
    <span><RefLink {id} />{#if reason}<span class="muted small">&nbsp;{reason}</span>{/if}</span>
  {/each}
{/snippet}

<h1>Checks</h1>
{#if types.length > 0}
  <ul class="checks" aria-label="Checks by type">
    {#each types as { kind, checks } (kind)}
      <li>
        <RefLink id={typeId(kind)} label={kindLabel(model.profile, kind)} />
        <div class="marks">
          {#each checks as { name, text, failures } (name)}
            <span class={["chip", failures.length > 0 ? "bad" : "good"]} title={text}>
              {#if failures.length > 0}<X size={12} aria-hidden="true" />{:else}<Check size={12} aria-hidden="true" />{/if}
              {name.replaceAll("_", " ")}<span class="visually-hidden">: {failures.length > 0 ? "fails" : "passes"}</span>
            </span>
          {/each}
          {#each checks.filter(({ failures }) => failures.length > 0) as { name, text, failures } (name)}
            <div class="failure" role="group" aria-label={name.replaceAll("_", " ")}>
              <span class="bad-text">{text}</span>
              {@render references(failures.slice(0, SHOWN))}
              {#if failures.length > SHOWN}
                <details>
                  <summary>{failures.length - SHOWN} more</summary>
                  {@render references(failures.slice(SHOWN))}
                </details>
              {/if}
            </div>
          {/each}
        </div>
      </li>
    {/each}
  </ul>
{:else}
  <p class="empty">No type of this project declares checks.</p>
{/if}

{#if model.attention.diagnostics.length > 0}
  <h2>Findings outside any node</h2>
  <DiagnosticList items={model.attention.diagnostics} />
{/if}
{#if model.attention.files.length > 0}
  <h2>Files not in canonical format</h2>
  <p class="muted"><code>dall fmt --write</code> rewrites them.</p>
  <ul>{#each model.attention.files as file (file)}<li><code>{file}</code></li>{/each}</ul>
{/if}
