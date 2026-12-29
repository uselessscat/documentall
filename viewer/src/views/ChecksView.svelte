<script lang="ts">
  import { ArrowLeft, X } from "@lucide/svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel } from "../lib/model/kinds";
  import { viewHref } from "../lib/navigation/router";
  import { checkResults, failingChecks, type CheckResult } from "../lib/presentation/checks";
  import CheckCard from "../components/checks/CheckCard.svelte";
  import CheckMark from "../components/checks/CheckMark.svelte";
  import DiagnosticList from "../components/ui/DiagnosticList.svelte";
  import KindTag from "../components/ui/KindTag.svelte";
  import SideCard from "../components/cards/SideCard.svelte";
  import SortableHead from "../components/ui/SortableHead.svelte";
  import Split from "../components/ui/Split.svelte";

  let { model }: { model: Model } = $props();

  const COLUMNS = ["check", "type", "why", "met by", "if not met"];
  const results = $derived(checkResults(model));
  const failing = $derived(failingChecks(model));

  const params = $derived(app.navigator.route.params);
  const selected = $derived(results.find(({ id }) => id === params.get("check")));
  /** Followed from the card of a check, or from a finding. */
  const opened = $derived(model.world.elements.get(params.get("open") ?? ""));

  const asked = ({ failures, passes, unchecked }: CheckResult) => failures.length + passes.length + unchecked.length;
  const metBy = (result: CheckResult) =>
    asked(result) > 0 ? `${result.passes.length} of ${asked(result)}` : "no documents";

  function cell(result: CheckResult, column: string): string {
    if (column === "type") return kindLabel(model.profile, result.kind);
    if (column === "why") return result.text;
    if (column === "met by") return metBy(result);
    if (column === "if not met") return result.check.severity;
    return result.name;
  }
  const rows = $derived.by(() => {
    const { key, descending } = app.navigator.sort;
    if (!key) return results;
    const direction = descending ? -1 : 1;
    const collator = new Intl.Collator("en", { numeric: true });
    return results.toSorted((a, b) => direction * collator.compare(cell(a, key), cell(b, key)));
  });

  function hrefOf(id: string): string {
    const next = new URLSearchParams(params);
    next.set("check", id);
    next.delete("open");
    return viewHref("checks", next);
  }
  /** The whole row opens its card; links and selected text keep their use. */
  function open(event: MouseEvent, id: string) {
    if (event.target instanceof Element && event.target.closest("a")) return;
    if (!getSelection()?.isCollapsed) return;
    app.navigator.go(hrefOf(id));
  }
  const close = () => app.navigator.setParams({ check: null, open: null });
</script>

<h1>Checks</h1>
{#if results.length > 0}<p class="text-muted">{failing} of {results.length} checks fail.</p>{/if}

{#snippet controls()}
  {#if opened && selected}
    <a
      class="icon"
      href={hrefOf(selected.id)}
      aria-label={`Back to ${selected.name}`}
      title={`Back to ${selected.name}`}
    >
      <ArrowLeft size={14} aria-hidden="true" />
    </a>
  {/if}
  <button class="icon" aria-label={`Close ${opened?.name ?? selected?.name ?? "card"}`} title="Close" onclick={close}>
    <X size={14} aria-hidden="true" />
  </button>
{/snippet}

{#snippet list()}
  <section class="overflow-auto" aria-label="Checks">
    {#if results.length > 0}
      <div class="table-scroll shrink-0">
        <table>
          <SortableHead columns={COLUMNS} />
          <tbody>
            {#each rows as result (result.id)}
              <!-- With the keyboard, the link of its name does the same. -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <tr
                aria-current={result.id === selected?.id ? "true" : undefined}
                onclick={(event) => open(event, result.id)}
              >
                <th scope="row">
                  <a class="text-inherit no-underline hover:underline" href={hrefOf(result.id)}>
                    <CheckMark name={result.name} state={result.state} />
                  </a>
                </th>
                <td><KindTag kind={result.kind} /></td>
                <td class="min-w-48 wrap-anywhere">{result.text}</td>
                <td>{metBy(result)}</td>
                <td>{result.check.severity}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else}
      <p class="py-8 text-muted">No document of this project has checks to meet.</p>
    {/if}
    {#if model.attention.diagnostics.length > 0}
      <h2>Findings outside any node</h2>
      <DiagnosticList items={model.attention.diagnostics} />
    {/if}
    {#if model.attention.files.length > 0}
      <h2>Files not in canonical format</h2>
      <p class="text-muted"><code>dall fmt --write</code> rewrites them.</p>
      <ul>
        {#each model.attention.files as file (file)}<li><code>{file}</code></li>{/each}
      </ul>
    {/if}
  </section>
{/snippet}

{#snippet side()}
  <section class="side relative min-h-0" aria-label="Card">
    {#if opened}
      <SideCard {model} element={opened} {controls} />
    {:else if selected}
      <div class="h-full">
        {#key selected.id}<CheckCard {model} result={selected} {controls} />{/key}
      </div>
    {/if}
  </section>
{/snippet}

<div class="listing flex min-h-96 flex-1 flex-col gap-2">
  <Split name="Resize table and card" first={list} second={opened || selected ? side : undefined} />
</div>
