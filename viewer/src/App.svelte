<script lang="ts">
  import { app } from "./lib/app.svelte";
  import { NAVIGATION } from "./lib/navigation";
  import { viewHref } from "./lib/router";
  import ChangeDialog from "./components/ChangeDialog.svelte";
  import DiagnosticList from "./components/DiagnosticList.svelte";
  import HoverCard from "./components/HoverCard.svelte";
  import Palette from "./components/Palette.svelte";
  import AttentionView from "./views/AttentionView.svelte";
  import BrowseView from "./views/BrowseView.svelte";
  import CoverageView from "./views/CoverageView.svelte";
  import GraphView from "./views/GraphView.svelte";
  import MatrixView from "./views/MatrixView.svelte";
  import NodeView from "./views/NodeView.svelte";
  import ProcessView from "./views/ProcessView.svelte";
  import SourcesView from "./views/SourcesView.svelte";
  import TraceView from "./views/TraceView.svelte";

  const model = $derived(app.model);
  const route = $derived(app.route);
  const isMac = /Mac|iPhone|iPad/.test(navigator.userAgent);

  function onkeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      if (model && !app.proposal) app.paletteOpen = !app.paletteOpen;
    }
  }
  async function ondrop(event: DragEvent) {
    const file = event.dataTransfer?.files[0];
    if (!file) return;
    event.preventDefault();
    app.assetUrls = {};
    app.openText(await file.text());
  }
</script>

<svelte:window {onkeydown} {ondrop} ondragover={(event) => event.preventDefault()} />

<a class="skip" href="#main" onclick={(event) => { event.preventDefault(); document.getElementById("main")?.focus(); }}>
  Skip to content
</a>

{#if model}
  {const { manifest } = $derived(model)}
  <header class="topbar">
    <a class="brand" href={viewHref("cards")}>{manifest.project}</a>
    <button class="search-button" onclick={() => (app.paletteOpen = true)}>
      Go to node or view <kbd>{isMac ? "⌘" : "Ctrl"} K</kbd>
    </button>
    <dl class="provenance" data-testid="provenance">
      <div><dt>Revision</dt><dd title={manifest.revision}>{manifest.revision.replace("sha256:", "").slice(0, 12)}</dd></div>
      <div><dt>As of</dt><dd>{manifest.as_of}</dd></div>
      <div><dt>Export</dt><dd>v{manifest.export_version}</dd></div>
      <div><dt>Mode</dt><dd>{app.canEdit ? "edit" : app.source === "file" ? "static file" : "read-only"}</dd></div>
    </dl>
    {#if app.source === "server"}
      <button disabled={app.loading} onclick={() => app.reload()}>{app.loading ? "Loading…" : "Reload"}</button>
    {/if}
  </header>
  <div class="layout">
    <nav class="sidebar" aria-label="Views">
      {#each NAVIGATION as { view, label } (view)}
        <a href={viewHref(view)} aria-current={route.name === "view" && route.view === view ? "page" : undefined}>
          {label}
          {#if view === "attention" && model.attention.total > 0}
            <span class="chip warn">{model.attention.total}</span>
          {:else if view === "coverage" && model.gaps.length > 0}
            <span class="chip bad">{model.gaps.length}</span>
          {/if}
        </a>
      {/each}
    </nav>
    <main id="main" tabindex="-1">
      {#if app.failure}
        <div class="banner bad" role="alert">
          <p>The model could not be reloaded, so this page still shows the previous revision.</p>
          {#if app.failure.diagnostics.length > 0}
            <DiagnosticList items={app.failure.diagnostics} />
          {:else}
            <p>{app.failure.message}</p>
          {/if}
        </div>
      {/if}
      {#if app.source === "server" && app.editable && !app.token}
        <p class="banner">Editing is on, but this tab has no session token. Open the URL printed by <code>dall view --edit</code>.</p>
      {/if}
      {#if app.notice}
        <p class="banner good" role="status">
          {app.notice} <button class="icon" aria-label="Dismiss" onclick={() => (app.notice = null)}>×</button>
        </p>
      {/if}
      {#if route.name === "node"}
        <NodeView {model} id={route.id} />
      {:else if route.view === "cards" || route.view === "list" || route.view === "table"}
        <BrowseView {model} mode={route.view} />
      {:else if route.view === "graph"}
        <GraphView {model} />
      {:else if route.view === "process"}
        <ProcessView {model} />
      {:else if route.view === "trace"}
        <TraceView {model} />
      {:else if route.view === "matrix"}
        <MatrixView {model} />
      {:else if route.view === "coverage"}
        <CoverageView {model} />
      {:else if route.view === "sources"}
        <SourcesView {model} />
      {:else}
        <AttentionView {model} />
      {/if}
    </main>
  </div>
  {#if app.paletteOpen}<Palette {model} />{/if}
  {#if app.proposal}<ChangeDialog proposal={app.proposal} />{/if}
  <HoverCard />
{:else if app.failure}
  <main id="main" class="fatal" tabindex="-1">
    <h1>The model cannot be shown</h1>
    {#if app.failure.diagnostics.length > 0}
      <p>Fix these problems and reload. <code>dall check</code> reports the same list.</p>
      <DiagnosticList items={app.failure.diagnostics} />
    {:else}
      <p>{app.failure.message}</p>
    {/if}
    {#if app.source === "server"}<button onclick={() => app.reload()}>Reload</button>{/if}
  </main>
{:else}
  <p class="fatal" role="status">Loading the model…</p>
{/if}
