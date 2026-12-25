<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { parseInline } from "../lib/presentation/formats/inline";
  import type { FieldValue, ModelNode } from "../lib/model/types";
  import InlineText from "./InlineText.svelte";
  import Prose from "./Prose.svelte";
  import RefLink from "./RefLink.svelte";

  let { node, field }: { node: ModelNode; field: FieldValue } = $props();

  const def = $derived(app.model?.profile.types[node.kind]?.fields[field.key]);
  const asset = $derived(
    node.assets.find((item) => item.field === field.key && item.path === field.value),
  );
  // Static exports carry their own asset locations; the server serves the rest.
  const url = $derived(
    asset && (app.source.kind === "file" ? app.source.assetUrls[asset.path] : asset.url),
  );
  const external = $derived(def?.type === "external" && /^https?:\/\//i.test(field.value));

  function size(bytes: number | null): string {
    if (bytes === null) return "missing";
    return bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KiB`;
  }
</script>

{#if field.value_kind === "ref"}
  <RefLink id={field.value} />{#if field.role}<span class="muted"> as {field.role}</span>{/if}
{:else if asset}
  {#if url && asset.media_type.startsWith("image/")}
    <img class="asset" src={url} alt={asset.path} />
  {/if}
  {#if url?.startsWith("data:")}
    <a href={url} download={asset.path.split("/").at(-1)}>{asset.path}</a>
  {:else if url}
    <a href={url} target="_blank" rel="noreferrer">{asset.path}</a>
  {:else}
    <span>{asset.path}</span>
  {/if}
  <span class="muted">{size(asset.bytes)}</span>
{:else if external}
  <a href={field.value} target="_blank" rel="noreferrer">{field.value}</a>
{:else if def?.type === "prose"}
  <Prose {node} text={field.value} format={def.format} />
{:else}
  <InlineText inline={parseInline(field.value, { isNode: (id) => app.model?.byId.has(id) ?? false })} />
{/if}
