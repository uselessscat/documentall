<script lang="ts">
  import type { Snippet } from "svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { ancestors, nodeText, summary } from "../lib/bundle";
  import type { Panel } from "../lib/editing/editor.svelte";
  import type { FieldValue, ModelNode } from "../lib/types";
  import { pathId, typeId } from "../lib/elements";
  import Badges from "./Badges.svelte";
  import Card from "./Card.svelte";
  import CopyButton from "./CopyButton.svelte";
  import DiagnosticList from "./DiagnosticList.svelte";
  import FieldValueView from "./FieldValueView.svelte";
  import NodePanel from "./NodePanel.svelte";
  import RefLink from "./RefLink.svelte";
  import Relations from "./Relations.svelte";

  let {
    model,
    node,
    via,
    controls,
  }: {
    model: Model;
    node: ModelNode;
    /** How it is reached, in a trace. */
    via?: string | undefined;
    controls: Snippet;
  } = $props();

  const form = $derived(app.editor.formOf(node));
  const panel = $derived(form?.panel);

  const type = $derived(model.profile.types[node.kind]);
  const element = $derived(model.world.elements.get(node.id));
  const path = $derived(ancestors(model, node).map(({ id }) => id));
  const diagnostics = $derived(model.diagnosticsByNode.get(node.id) ?? []);
  const canEdit = $derived(app.canEdit);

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

  const toggle = (next: Panel) => app.editor.toggle(model, node, next);

  function setFlag(flag: string | null) {
    const title = flag ? `Flag ${node.id} as ${flag}` : `Clear the flag of ${node.id}`;
    const change = { type: "ops" as const, ops: [{ op: "flag" as const, id: node.id, flag }] };
    void app.editor.propose(() => ({ title, change }));
  }
  function acknowledge() {
    // The hash that was read, also when previewed again over another revision:
    // if the node changed since, the engine asks to read it first.
    const change = { type: "ack" as const, targets: [{ id: node.id, at: node.subtree_hash }] };
    const title = `Acknowledge ${node.id}`;
    void app.editor.propose(() => ({ title, change }));
  }
</script>

{#if element}
<Card {element} name={node.id} title={node.title} markdown={nodeText(node)} {path} file={node.file} {via} {controls}>
  {#snippet badges()}<Badges {node} />{/snippet}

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
    {#if form}{#key form}<NodePanel {model} {form} />{/key}{/if}
  {/if}

  {#if groups.length > 0}
    <dl class="fields">
      {#each groups as [key, values] (key)}
        <dt>
          {key.replaceAll("_", " ")}
          <CopyButton text={values.map((field) => field.value).join("\n")} label={`Copy ${key.replaceAll("_", " ")}`} />
        </dt>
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
      <ol class="relation-group">
        {#each node.children as id (id)}
          {const child = $derived(model.byId.get(id))}
          <li><RefLink {id} /> <span class="muted clip">{child ? summary(child) : ""}</span></li>
        {/each}
      </ol>
    </section>
  {/if}

  <details class="identity">
    <summary>Identity</summary>
    <dl class="fields">
      <dt>type</dt>
      <dd><RefLink id={typeId(node.kind)} /> <code>{node.kind}</code></dd>

      <dt>nid</dt>
      <dd><code>{node.nid}</code></dd>
      <dt>hash</dt>
      <dd><code>{node.hash}</code></dd>
      <dt>subtree hash</dt>
      <dd><code>{node.subtree_hash}</code></dd>
      <dt>ack</dt>
      <dd><code>{node.ack ?? "none"}</code></dd>
      <dt>source</dt>
      <dd><RefLink id={pathId(node.file)} label={node.file} /> bytes {node.span.start}–{node.span.end}</dd>
    </dl>
  </details>
</Card>
{/if}
