<script lang="ts">
  import { app, type Proposal } from "../lib/app.svelte";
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
  const close = () => {
    if (!proposal.writing) app.proposal = null;
  };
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
    {#if proposal.failure.conflict}
      <p role="alert">
        The model changed since this page loaded it, so nothing was written. Load the current version and preview
        this change again.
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
        {#each result.impact as entry, index (entry.id)}{index > 0 ? ", " : ""}<RefLink id={entry.id} />{/each}
      </p>
    {/if}
    {#if proposal.preview && proposal.preview.diagnostics.length > 0}
      <details>
        <summary>Warnings after the change ({proposal.preview.diagnostics.length})</summary>
        <DiagnosticList items={proposal.preview.diagnostics} />
      </details>
    {/if}
  {:else}
    <p role="status">Checking the change…</p>
  {/if}
  <footer class="row">
    {#if proposal.failure?.conflict}
      <button class="primary" onclick={() => app.reloadAndRetry()}>Load current version and retry</button>
    {:else if result && !unchanged}
      <button class="primary" disabled={proposal.writing} onclick={() => app.confirm()}>
        {proposal.writing ? "Writing…" : "Write to working tree"}
      </button>
    {/if}
    <button disabled={proposal.writing} onclick={close}>{proposal.failure ? "Close" : "Cancel"}</button>
  </footer>
</dialog>
