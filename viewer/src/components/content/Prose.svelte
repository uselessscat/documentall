<script lang="ts">
  import { app } from "../../lib/app.svelte";
  import { normalizeAssetPath, relativeTarget } from "../../lib/model/assets";
  import type { ModelNode } from "../../lib/model/types";
  import { formats } from "../../lib/presentation/formats/index";
  import Blocks from "./Blocks.svelte";

  let { text, format, node }: { text: string; format?: string | undefined; node?: ModelNode } = $props();
  const blocks = $derived(
    formats.get(format).parse(text, {
      isNode: (id) => app.model?.byId.has(id) ?? false,
      asset: (target) => {
        const model = app.model;
        if (!node || !model) return undefined;
        const relative = relativeTarget(node.file, target);
        if (!relative) return undefined;
        const asset = model.assets.get(relative.path);
        const url =
          app.source.kind === "file"
            ? (app.source.assetUrls[asset?.path ?? ""] ??
              app.source.assetUrls[relative.path] ??
              (asset && app.source.assetUrls[normalizeAssetPath(asset.path) ?? ""]))
            : asset?.url;
        if (!url) return undefined;
        const image = asset?.media_type.startsWith("image/") ?? /\.(svg|png|jpe?g|gif|webp)$/i.test(relative.path);
        return { url: `${url}${relative.suffix}`, image };
      },
    }),
  );
</script>

<div class="prose flex max-w-[70ch] flex-col gap-2.5"><Blocks {blocks} /></div>
