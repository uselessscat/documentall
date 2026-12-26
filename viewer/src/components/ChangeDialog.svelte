<script lang="ts">
  import { app } from "../lib/app.svelte";
  import type { Proposal } from "../lib/editing/editor.svelte";
  import DiagnosticList from "./DiagnosticList.svelte";
  import RefLink from "./RefLink.svelte";

  let { proposal }: { proposal: Proposal } = $props();

  let dialog: HTMLDialogElement;
  $effect(() => dialog.showModal());

  const result = $derived(proposal.preview?.data ?? null);
  const unchanged = $derived(result !== null && result.changed_files.length === 0);
  // The engine reports every pending acknowledgement; only those this change
  // introduces matter here.
  const newlyPending = $derived(
    [...(result?.stale_acks ?? []), ...(result?.ack_needed ?? [])].filter(
      (entry) => (app.model?.byId.get(entry.id)?.ack_status ?? "ok") === "ok",
    ),
  );
  const lineClass = (line: string) =>
    line.startsWith("@@")
      ? "hunk"
      : line.startsWith("+++") || line.startsWith("---")
        ? "file"
        : line.startsWith("+")
          ? "added"
          : line.startsWith("-")
            ? "removed"
            : "";
  const editor = app.editor;
  const close = () => editor.dismiss();
  const status = $derived(proposal.failure?.status);
  /** The write got no answer: only repeating it tells what happened. */
  const unknown = $derived(status === 0 && (proposal.direct || proposal.preview !== null));
  /** Another program was writing. */
  const busy = $derived(status === 503);
  /** Another attempt may work: the model changed or the preview expired. */
  const again = $derived(status === 409 || status === 410 || editor.outdated);
</script>

<dialog
  bind:this={dialog}
  class="change"
  aria-labelledby="change-title"
  oncancel={(event) => {
    event.preventDefault();
    close();
  }}
>
  <h2 id="change-title">{proposal.title}</h2>
  {#if proposal.failure}
    {#if unknown}
      <p role="alert">
        {proposal.failure.message} The change may or may not have been written. Trying again is safe: it is never
        written twice.
      </p>
    {:else if busy}
      <p role="alert">Another program is still writing this project, so nothing was written. Try again in a moment.</p>
    {:else if status === 409}
      <p role="alert">
        The model changed since this page loaded it, so nothing was written. Load the current version and
        {proposal.direct ? "try again" : "preview this change again"}.
      </p>
    {:else}
      <p role="alert">The change was rejected and nothing was written.</p>
      {#if proposal.failure.diagnostics.length > 0}
        <DiagnosticList items={proposal.failure.diagnostics} />
      {:else}
        <p>{proposal.failure.message}</p>
      {/if}
    {/if}
  {:else if result}
    {#if editor.outdated}
      <p role="alert">The model changed after this preview. Preview the change again before writing it.</p>
    {/if}
    {#if unchanged}
      <p>The model already looks like this. Nothing to write.</p>
    {:else}
      <pre class="diff" data-testid="diff">{#each result.diff.trimEnd().split("\n") as line, index (index)}<span
            class={lineClass(line)}>{line}{"\n"}</span
          >{/each}</pre>
    {/if}
    {#if newlyPending.length > 0}
      <h3>Will need acknowledgement</h3>
      <p>
        {#each newlyPending as entry, index (entry.id)}{index > 0 ? ", " : ""}<RefLink id={entry.id} />{/each}
      </p>
    {/if}
    {#if result.impact && result.impact.length > 0}
      <h3>Depends on what changes</h3>
      <p>
        {#each result.impact as entry, index (entry.id)}{index > 0 ? ", " : ""}<RefLink id={entry.id} />{/each}{#if (result.impact_total ?? 0) > result.impact.length}, and {(result.impact_total ?? 0) - result.impact.length} more through them{/if}
      </p>
    {/if}
    {#if proposal.preview && proposal.preview.diagnostics.length > 0}
      <details>
        <summary>New warnings ({proposal.preview.diagnostics.length})</summary>
        <DiagnosticList items={proposal.preview.diagnostics} />
      </details>
    {/if}
  {:else}
    <p role="status">Checking the change…</p>
  {/if}
  <footer class="row">
    {#if again}
      <button class="primary" onclick={() => editor.retry()}>Load current version and retry</button>
    {:else if unknown || busy}
      <button class="primary" onclick={() => (proposal.direct ? editor.retry() : editor.confirm())}>Try again</button>
    {:else if result && !unchanged && !proposal.failure}
      <button class="primary" disabled={proposal.writing} onclick={() => editor.confirm()}>
        {proposal.writing ? "Writing…" : "Write to working tree"}
      </button>
    {/if}
    <button disabled={proposal.writing} onclick={close}>{proposal.failure ? "Close" : "Cancel"}</button>
  </footer>
</dialog>
