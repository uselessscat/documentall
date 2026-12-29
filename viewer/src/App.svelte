<script lang="ts">
  import { Tooltip } from "bits-ui";
  import { X } from "@lucide/svelte";
  import { app } from "./lib/app.svelte";
  import { NAVIGATION, VIEW_ICONS } from "./lib/navigation/menu";
  import { nodeHref, viewHref } from "./lib/navigation/router";
  import { failingChecks } from "./lib/presentation/checks";
  import ChangeDialog from "./components/editing/ChangeDialog.svelte";
  import DiagnosticList from "./components/ui/DiagnosticList.svelte";
  import NodePanel from "./components/editing/NodePanel.svelte";
  import Palette from "./components/navigation/Palette.svelte";
  import ChecksView from "./views/ChecksView.svelte";
  import ExploreView from "./views/ExploreView.svelte";
  import MatrixView from "./views/MatrixView.svelte";
  import TableView from "./views/TableView.svelte";
  import TraceView from "./views/TraceView.svelte";

  const model = $derived(app.model);
  const route = $derived(app.navigator.route);
  const { live, editor } = app;
  const failing = $derived(model ? failingChecks(model) : 0);
  const lost = $derived(editor.forms.filter((form) => form.lost));
  const sync = $derived(
    editor.saving
      ? "saving…"
      : live.failure === null
        ? "live"
        : live.failure.status === 0
          ? "disconnected"
          : "problems on disk",
  );

  function onkeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      if (model && !editor.proposal) app.paletteOpen = !app.paletteOpen;
    }
  }
  async function ondrop(event: DragEvent) {
    const file = event.dataTransfer?.files[0];
    if (!file) return;
    event.preventDefault();
    app.openExport(await file.text());
  }
</script>

<svelte:window {onkeydown} {ondrop} ondragover={(event) => event.preventDefault()} />

<a
  class="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-20 focus:bg-surface focus:px-3 focus:py-1.5"
  href="#main"
  onclick={(event) => {
    event.preventDefault();
    document.getElementById("main")?.focus();
  }}
>
  Skip to content
</a>

<Tooltip.Provider delayDuration={250}>
  {#if model}
    {const { manifest } = $derived(model)}
    <header class="z-5 flex shrink-0 flex-wrap items-center gap-x-5 gap-y-2 border-b border-line bg-surface px-4 py-2">
      <a class="font-semibold text-ink no-underline" href={viewHref("explore")}>{manifest.project}</a>
      {#if app.startDocument}
        <a
          class="rounded-md border border-action px-2 py-0.5 text-sm font-semibold text-action no-underline hover:bg-action/10"
          href={nodeHref(app.startDocument)}
        >
          Start here
        </a>
      {/if}
      <dl class="ml-auto flex flex-wrap gap-x-4 gap-y-1 text-sm max-[900px]:ml-0" data-testid="provenance">
        <div class="flex gap-1.5">
          <dt class="text-muted">Revision</dt>
          <dd title={manifest.revision}>{manifest.revision.replace("sha256:", "").slice(0, 12)}</dd>
        </div>
        {#if app.source.kind === "server"}
          <div class="flex gap-1.5">
            <dt class="text-muted">Sync</dt>
            <dd class={{ "text-error": live.failure !== null }} data-testid="sync">{sync}</dd>
          </div>
        {/if}
        <div class="flex gap-1.5">
          <dt class="text-muted">Mode</dt>
          <dd>{app.source.canEdit ? "edit" : app.source.kind === "file" ? "static file" : "read-only"}</dd>
        </div>
      </dl>
      {#if app.source.kind === "server"}
        <button disabled={live.loading} onclick={() => live.reload()}>{live.loading ? "Loading…" : "Reload"}</button>
      {/if}
    </header>
    <nav class="flex shrink-0 gap-1 overflow-x-auto border-b border-line bg-surface px-3" aria-label="Views">
      {#each NAVIGATION as { view, label } (view)}
        {const active = $derived(route.name === "node" ? view === "explore" : route.view === view)}
        {const Icon = $derived(VIEW_ICONS[view])}
        <a
          class="flex items-center gap-1.5 border-b-2 border-transparent px-3 py-1.5 whitespace-nowrap text-muted no-underline hover:text-ink aria-[current=page]:border-action aria-[current=page]:font-semibold aria-[current=page]:text-ink"
          href={app.viewLink(view)}
          aria-current={active ? "page" : undefined}
        >
          <Icon class="shrink-0" size={15} strokeWidth={1.5} aria-hidden="true" />
          {label}
          {#if view === "checks" && failing > 0}<span class="badge bg-error-soft text-error">{failing}</span>{/if}
        </a>
      {/each}
    </nav>
    <!-- What is typed or clicked while saving would be lost when its form closes. -->
    <main id="main" tabindex="-1" inert={editor.saving}>
      {#if live.failure}
        <div class="rounded-md bg-error-soft px-3.5 py-2.5" role="alert">
          {#if editor.unread}
            <p>
              <strong>Saved to disk.</strong> Only loading the new version failed.
              <button disabled={live.loading} onclick={() => live.reload()}>Retry loading</button>
            </p>
          {:else}
            <p>The model could not be reloaded, so this page still shows the last valid revision.</p>
          {/if}
          {#if live.failure.diagnostics.length > 0}
            <DiagnosticList items={live.failure.diagnostics} />
          {:else}
            <p>{live.failure.message}</p>
          {/if}
        </div>
      {/if}
      {#if app.source.kind === "server" && app.source.editable && !app.source.token}
        <p class="rounded-md bg-raised px-3.5 py-2.5">
          Editing is on, but this tab has no session token. Open the URL printed by <code>dall view --edit</code>.
        </p>
      {/if}
      {#if editor.notice}
        <p class="flex items-center gap-2 rounded-md bg-success-soft px-3.5 py-2.5" role="status">
          {editor.notice}
          <button class="icon" aria-label="Dismiss" onclick={() => (editor.notice = null)}>
            <X size={14} aria-hidden="true" />
          </button>
        </p>
      {/if}
      {#each lost as form (form)}
        <section class="rounded-md bg-error-soft px-3.5 py-2.5" aria-label={`Draft of ${form.node.id}`}>
          <p role="alert">
            {form.node.id} is no longer in the model{model.byId.has(form.node.id)
              ? ": another node has that ID now"
              : ""}. What you wrote is kept here until you discard it.
          </p>
          <NodePanel {model} {form} />
        </section>
      {/each}
      {#if route.name === "node" || route.view === "explore"}
        <ExploreView {model} />
      {:else if route.view === "table"}
        <TableView {model} />
      {:else if route.view === "trace"}
        <TraceView {model} />
      {:else if route.view === "matrix"}
        <MatrixView {model} />
      {:else}
        <ChecksView {model} />
      {/if}
    </main>
    {#if app.paletteOpen}<Palette {model} />{/if}
    {#if editor.proposal && !editor.saving}<ChangeDialog proposal={editor.proposal} />{/if}
  {:else if live.failure}
    <main id="main" class="mx-auto my-12 max-w-208" tabindex="-1">
      <h1>The model cannot be shown</h1>
      {#if live.failure.diagnostics.length > 0}
        <p>Fix these problems and reload. <code>dall check</code> reports the same list.</p>
        <DiagnosticList items={live.failure.diagnostics} />
      {:else}
        <p>{live.failure.message}</p>
      {/if}
      {#if app.source.kind === "server"}<button onclick={() => live.reload()}>Reload</button>{/if}
    </main>
  {:else}
    <p class="mx-auto my-12 max-w-208" role="status">Loading the model…</p>
  {/if}
</Tooltip.Provider>
