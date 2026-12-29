<script lang="ts">
  import type { Snippet } from "svelte";
  import { app, type Model } from "../../lib/app.svelte";
  import { ancestors, textOf } from "../../lib/model/nodes";
  import { nodeText } from "../../lib/presentation/markdown";
  import { fieldGroups } from "../../lib/presentation/node";
  import { ANSWER_LABELS, nodeChecks } from "../../lib/presentation/checks";
  import type { Panel } from "../../lib/editing/editor.svelte";
  import type { ModelNode } from "../../lib/model/types";
  import { typeId } from "../../lib/model/ids";
  import Badges from "../ui/Badges.svelte";
  import Card from "./Card.svelte";
  import CheckMark from "../checks/CheckMark.svelte";
  import CopyButton from "../ui/CopyButton.svelte";
  import DiagnosticList from "../ui/DiagnosticList.svelte";
  import ExpandButton from "../ui/ExpandButton.svelte";
  import FieldValueView from "./FieldValueView.svelte";
  import Location from "../ui/Location.svelte";
  import NodePanel from "../editing/NodePanel.svelte";
  import Part from "./Part.svelte";
  import RefLink from "../ui/RefLink.svelte";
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

  const type = $derived(model.profile.types[node.type]);
  const element = $derived(model.world.elements.get(node.id));
  const path = $derived(ancestors(model, node).map(({ id }) => id));
  const diagnostics = $derived(model.diagnosticsByNode.get(node.id) ?? []);
  const canEdit = $derived(app.source.canEdit);

  const checks = $derived(nodeChecks(model, node));
  const groups = $derived(fieldGroups(node, type));

  const toggle = (next: Panel) => app.editor.toggle(model, node, next);

  function setFlag(flag: string | null) {
    const title = flag ? `Flag ${node.id} as ${flag}` : `Clear the flag of ${node.id}`;
    const change = { type: "ops" as const, ops: [{ op: "flag" as const, id: node.id, flag }] };
    void app.editor.save(() => ({ title, change }));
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
    // The hash that was read, also when tried again over another revision:
    // if the node changed since, the engine asks to read it first.
    const change = { type: "ack" as const, targets: [{ id: node.id, at: node.subtree_hash }], as_text: onlyText };
    const title = `Acknowledge ${node.id}`;
    void app.editor.save(() => ({ title, change }));
  }
</script>

{#if element}
  <Card {element} name={node.id} markdown={nodeText(node)} {via} {controls}>
    {#snippet alerts()}<Badges {node} />{/snippet}

    {#if canEdit}
      <div class="row pb-1" role="toolbar" aria-label="Node actions">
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

    <Part title="Identity">
      <dl class="fields">
        <dt>
          location
          <CopyButton text={`${node.file} bytes ${node.span.start}–${node.span.end}`} label="Copy source" />
        </dt>
        <dd>
          <Location {path} file={node.file} />
          <span class="text-sm text-muted">bytes {node.span.start}–{node.span.end}</span>
        </dd>
        <dt>
          type
          <CopyButton text={node.type} label="Copy type" />
        </dt>
        <dd><RefLink id={typeId(node.type)} /> <code>{node.type}</code></dd>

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
        <dd>
          <code>{node.ack ?? "none"}</code>
          <div class="text-sm text-muted">
            {!node.needs_ack
              ? "ack not required: nothing refers to it, or its parent covers it"
              : `ack ${node.ack_status}`}
          </div>
        </dd>
      </dl>
    </Part>

    {#if checks.length > 0}
      <Part title="Checks">
        {#snippet brief()}{#each checks as { name, status } (name)}<CheckMark {name} {status} />{/each}{/snippet}
        <dl class="fields">
          {#each checks as { name, status, text, evidence } (name)}
            <dt><RefLink id={typeId(node.type)} label={name.replaceAll("_", " ")} /></dt>
            <dd>
              <div>
                <span
                  class={[
                    "whitespace-nowrap",
                    status === "met"
                      ? "text-success"
                      : status === "failed" || status === "missing"
                        ? "text-error"
                        : "text-muted",
                  ]}
                >
                  {ANSWER_LABELS[status]}
                </span>
                · {text}
              </div>
              {#each evidence as test, index (index)}
                <div>
                  {#if test.kind === "url"}
                    <a href={test.target} target="_blank" rel="noreferrer">{test.target}</a>
                  {:else}
                    <code class="path">{test.target}</code>
                  {/if}
                  <span class="text-muted">{test.strategy}: {test.status.replaceAll("_", " ")}</span>
                  {#if test.detail}<span class="text-sm text-muted">{test.detail}</span>{/if}
                </div>
              {/each}
            </dd>
          {/each}
        </dl>
      </Part>
    {/if}

    {#if diagnostics.length > 0}
      <Part title="Diagnostics" open><DiagnosticList items={diagnostics} showNode={false} /></Part>
    {/if}

    {#if groups.length > 0}
      <Part title="Fields" open>
        <dl class="fields">
          {#each groups as [key, values] (key)}
            <dt>
              {key.replaceAll("_", " ")}
              <CopyButton
                text={values.map(({ value }) => textOf(value)).join("\n")}
                label={`Copy ${key.replaceAll("_", " ")}`}
              />
              {#if type?.fields[key]?.kind === "prose"}
                <ExpandButton
                  label={`Expand ${key.replaceAll("_", " ")}`}
                  onclick={() => (app.reading = { id: node.id, field: key })}
                />
              {/if}
            </dt>
            <dd>
              {#each values as field, index (index)}
                <div><FieldValueView {node} {field} /></div>
              {/each}
            </dd>
          {/each}
        </dl>
      </Part>
    {/if}

    <Relations {node} {model} />
  </Card>
{/if}
