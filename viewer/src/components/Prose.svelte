<script lang="ts">
  import { app } from "../lib/app.svelte";
  import { formats } from "../lib/presentation/formats/index";
  import Blocks from "./Blocks.svelte";

  let { text, format }: { text: string; format?: string | undefined } = $props();
  const blocks = $derived(formats.get(format).parse(text, { isNode: (id) => app.model?.byId.has(id) ?? false }));
</script>

<div class="prose"><Blocks {blocks} /></div>
