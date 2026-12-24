<script lang="ts">
  import { app, type Model } from "../lib/app.svelte";
  import { ancestors, summary } from "../lib/bundle";
  import { nodeHref } from "../lib/router";
  import type { FieldValue, ModelNode } from "../lib/types";
  import Badges from "./Badges.svelte";
  import CreateNode from "./CreateNode.svelte";
  import DeleteNode from "./DeleteNode.svelte";
  import DiagnosticList from "./DiagnosticList.svelte";
  import EditFields from "./EditFields.svelte";
  import FieldValueView from "./FieldValueView.svelte";
  import KindTag from "./KindTag.svelte";
  import MoveNode from "./MoveNode.svelte";
  import RefLink from "./RefLink.svelte";
  import Relations from "./Relations.svelte";
  import RenameNode from "./RenameNode.svelte";

  let { model, node, aside = false }: { model: Model; node: ModelNode; aside?: boolean } = $props();

  type Panel = "edit" | "child" | "move" | "rename" | "delete";
  let panel = $state<Panel | null>(null);

  const type = $derived(model.profile.types[node.kind]);
  const path = $derived(ancestors(model, node));
  const diagnostics = $derived(model.diagnosticsByNode.get(node.id) ?? []);
  const canEdit = $derived(app.canEdit && !aside);

  // Title and state already head the card; statement-like prose reads first.
  const LEAD = ["statement", "description"];
  const groups = $derived.by(() => {
    const byKey = new Map<string, FieldValue[]>();
    for (const field of node.fields) {
      if (field.key === "title" || field.value_kind === "ref") continue;
      byKey.set(field.key, [...(byKey.get(field.key) ?? []), field]);
    }
    const order = [...LEAD, ...Object.keys(type?.fields ?? {})];
    const rank = (key: string) => (order.includes(key) ? order.indexOf(key) : order.length);
    return [...byKey].sort(([a], [b]) => rank(a) - rank(b));
  });

  const toggle = (next: Panel) => (panel = panel === next ? null : next);
  const close = () => (panel = null);

  function setFlag(flag: string | null) {
    const title = flag ? `Flag ${node.id} as ${flag}` : `Clear the flag of ${node.id}`;
    void app.propose(title, { type: "ops", ops: [{ op: "flag", id: node.id, flag }] });
  }
  function acknowledge() {
    const targets = [{ id: node.id, at: node.subtree_hash }];
    void app.propose(`Acknowledge ${node.id}`, { type: "ack", targets });
  }
</script>

<article class="card full" data-testid={aside ? "side-card" : "node-card"} data-id={node.id}>
  <nav class="breadcrumbs" aria-label="Containment">
    {#each path as ancestor (ancestor.id)}<RefLink id={ancestor.id} /> <span aria-hidden="true">›</span> {/each}
    <span class="muted path">{node.file}</span>
  </nav>
  <header>
    <div class="row spread">
      <div class="row"><KindTag kind={node.kind} /> <strong class="id">{node.id}</strong></div>
      {#if aside}
        <button class="icon" aria-label={`Close ${node.id}`} onclick={() => app.closeBeside(node.id)}>×</button>
      {/if}
    </div>
    {#if aside}
      <h2><a href={nodeHref(node.id)}>{node.title ?? summary(node)}</a></h2>
    {:else if node.title}
      <h1>{node.title}</h1>
    {:else}
      <h1 class="visually-hidden">{node.id}</h1>
    {/if}
    <div class="row"><Badges {node} /></div>
  </header>

  {#if canEdit}
    <div class="row actions" role="toolbar" aria-label="Node actions">
      <button aria-pressed={panel === "edit"} onclick={() => toggle("edit")}>Edit fields</button>
      {#if (type?.children.length ?? 0) > 0}
        <button aria-pressed={panel === "child"} onclick={() => toggle("child")}>Add child</button>
      {/if}
      {#if node.parent}
        <button aria-pressed={panel === "move"} onclick={() => toggle("move")}>Move</button>
      {/if}
      <button aria-pressed={panel === "rename"} onclick={() => toggle("rename")}>Rename</button>
      <button aria-pressed={panel === "delete"} onclick={() => toggle("delete")}>Delete</button>
      {#each model.profile.flag_values as flag (flag)}
        {#if node.flag === flag}
          <button onclick={() => setFlag(null)}>Clear {flag}</button>
        {:else}
          <button onclick={() => setFlag(flag)}>Mark {flag}</button>
        {/if}
      {/each}
      {#if node.ack_status !== "ok"}
        <button onclick={acknowledge}>Acknowledge as read</button>
      {/if}
    </div>
    {#key node.id}
      {#if panel === "edit"}
        <EditFields {model} {node} onclose={close} />
      {:else if panel === "child"}
        <CreateNode {model} parent={node} onclose={close} />
      {:else if panel === "move"}
        <MoveNode {model} {node} onclose={close} />
      {:else if panel === "rename"}
        <RenameNode {node} onclose={close} />
      {:else if panel === "delete"}
        <DeleteNode {model} {node} onclose={close} />
      {/if}
    {/key}
  {/if}

  {#if groups.length > 0}
    <dl class="fields">
      {#each groups as [key, values] (key)}
        <dt>{key.replaceAll("_", " ")}</dt>
        <dd>
          {#each values as field, index (index)}
            <div><FieldValueView {node} {field} /></div>
          {/each}
        </dd>
      {/each}
    </dl>
  {/if}

  {#if diagnostics.length > 0}
    <section>
      <h3>Diagnostics</h3>
      <DiagnosticList items={diagnostics} showNode={false} />
    </section>
  {/if}

  <Relations {node} {model} />

  {#if node.children.length > 0}
    <section>
      <h3>Contains</h3>
      <ol class="children">
        {#each node.children as id (id)}
          {const child = $derived(model.byId.get(id))}
          {#if child}
            <li class="card">
              <div class="row"><KindTag kind={child.kind} /> <RefLink {id} /> <Badges node={child} compact /></div>
              <p>{summary(child)}</p>
            </li>
          {/if}
        {/each}
      </ol>
    </section>
  {/if}

  <details class="identity">
    <summary>Identity</summary>
    <dl class="fields">
      <dt>type</dt>
      <dd><code>{node.kind}</code></dd>
      <dt>nid</dt>
      <dd><code>{node.nid}</code></dd>
      <dt>hash</dt>
      <dd><code>{node.hash}</code></dd>
      <dt>subtree hash</dt>
      <dd><code>{node.subtree_hash}</code></dd>
      <dt>ack</dt>
      <dd><code>{node.ack ?? "none"}</code></dd>
      <dt>source</dt>
      <dd><code>{node.file}</code> bytes {node.span.start}–{node.span.end}</dd>
    </dl>
  </details>
</article>
