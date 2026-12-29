<script lang="ts">
  import { app } from "../../lib/app.svelte";
  import { parseInline } from "../../lib/presentation/formats/inline";
  import { textOf } from "../../lib/model/nodes";
  import type { FieldValue, ModelNode } from "../../lib/model/types";
  import InlineText from "../content/InlineText.svelte";
  import Prose from "../content/Prose.svelte";
  import RefLink from "../ui/RefLink.svelte";

  let { node, field }: { node: ModelNode; field: FieldValue } = $props();

  const def = $derived(app.model?.profile.types[node.type]?.fields[field.field]);
  const value = $derived(field.value);
  const text = $derived(textOf(value));
  const asset = $derived(node.assets.find((item) => item.field === field.field && item.path === text));
  // Static exports carry their own asset locations; the server serves the rest.
  const url = $derived(asset && (app.source.kind === "file" ? app.source.assetUrls[asset.path] : asset.url));
  const external = $derived(def?.kind === "external" && /^https?:\/\//i.test(text));

  function size(bytes: number | null): string {
    if (bytes === null) return "missing";
    return bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KiB`;
  }
</script>

{#if value.kind === "ref"}
  <RefLink id={value.id} />{#if value.role}<span class="text-muted"> as {value.role}</span>{/if}
{:else if asset}
  {#if url && asset.media_type.startsWith("image/")}
    <img class="block max-h-96 max-w-full" src={url} alt={asset.path} />
  {/if}
  {#if url?.startsWith("data:")}
    <a href={url} download={asset.path.split("/").at(-1)}>{asset.path}</a>
  {:else if url}
    <a href={url} target="_blank" rel="noreferrer">{asset.path}</a>
  {:else}
    <span>{asset.path}</span>
  {/if}
  <span class="text-muted">{size(asset.bytes)}</span>
{:else if external}
  <a href={text} target="_blank" rel="noreferrer">{text}</a>
{:else if def?.kind === "prose"}
  <Prose {node} {text} format={def.format} />
{:else}
  <InlineText inline={parseInline(text, { isNode: (id) => app.model?.byId.has(id) ?? false })} />
{/if}
