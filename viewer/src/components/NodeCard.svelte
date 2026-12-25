<script lang="ts">
  import type { Snippet } from "svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { ancestors, summary } from "../lib/model/nodes";
  import { nodeText } from "../lib/presentation/markdown";
  import { fieldGroups } from "../lib/presentation/node";
  import type { Panel } from "../lib/editing/editor.svelte";
  import type { ModelNode } from "../lib/model/types";
  import { pathId, typeId } from "../lib/model/ids";
  import Badges from "./Badges.svelte";
  import Card from "./Card.svelte";
  import CopyButton from "./CopyButton.svelte";
  import DiagnosticList from "./DiagnosticList.svelte";
  import ExpandButton from "./ExpandButton.svelte";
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
  const canEdit = $derived(app.source.canEdit);

  const groups = $derived(fieldGroups(node, type));

  const toggle = (next: Panel) => app.editor.toggle(model, node, next);

  function setFlag(flag: string | null) {
    const title = flag ? `Flag ${node.id} as ${flag}` : `Clear the flag of ${node.id}`;
    const change = { type: "ops" as const, ops: [{ op: "flag" as const, id: node.id, flag }] };
    void app.editor.propose(() => ({ title, change }));
  }
  /** What acknowledging this node accepts as text: its children count too. */
  const onlyText = $derived.by(() => {
    const names = new Set<string>();
    const pending = [node.id];
    for (let id = pending.pop(); id !== undefined; id = pending.pop()) {
      const found = model.byId.get(id);
      found?.unresolved?.forEach((name) => names.add(name));
      pending.push(...(found?.children ?? []));
    }
    return [...names].sort();
  });

  function acknowledge() {
    // The hash that was read, also when previewed again over another revision:
    // if the node changed since, the engine asks to read it first.
    const change = { type: "ack" as const, targets: [{ id: node.id, at: node.subtree_hash }], as_text: onlyText };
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
        <button onclick={acknowledge}>
          {onlyText.length > 0
            ? `Acknowledge with ${onlyText.map((name) => `@${name}`).join(", ")} as text`
            : "Acknowledge as read"}
        </button>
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
          {#if type?.fields[key]?.type === "prose"}
            <ExpandButton label={`Expand ${key.replaceAll("_", " ")}`} onclick={() => (app.reading = { id: node.id, field: key })} />
          {/if}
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

  {#if node.tests}
    <section>
      <h3>Tests</h3>
      <ul class="relation-group">
        {#each node.tests as test, index (index)}
          <li>
            {#if test.kind === "url"}
              <a href={test.target} target="_blank" rel="noreferrer">{test.target}</a>
            {:else}
              <code class="path">{test.target}</code>
            {/if}
            <span class="muted" title={test.detail}>{test.strategy}: {test.status.replaceAll("_", " ")}</span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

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
      <dt>
        type
        <CopyButton text={node.kind} label="Copy type" />
      </dt>
      <dd><RefLink id={typeId(node.kind)} /> <code>{node.kind}</code></dd>

      <dt>
        nid
        <CopyButton text={node.nid} label="Copy nid" />
      </dt>
      <dd><code>{node.nid}</code></dd>
      <dt>
        hash
        <CopyButton text={node.hash} label="Copy hash" />
      </dt>
      <dd><code>{node.hash}</code></dd>
      <dt>
        subtree hash
        <CopyButton text={node.subtree_hash} label="Copy subtree hash" />
      </dt>
      <dd><code>{node.subtree_hash}</code></dd>
      <dt>
        ack
        <CopyButton text={node.ack ?? "none"} label="Copy ack" />
      </dt>
      <dd><code>{node.ack ?? "none"}</code></dd>
      <dt>
        source
        <CopyButton text={`${node.file} bytes ${node.span.start}–${node.span.end}`} label="Copy source" />
      </dt>
      <dd><RefLink id={pathId(node.file)} label={node.file} /> bytes {node.span.start}–{node.span.end}</dd>
    </dl>
  </details>
</Card>
{/if}
