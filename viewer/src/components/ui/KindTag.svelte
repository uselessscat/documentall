<script lang="ts">
  import { Circle, Diamond, File, Folder, Square, Triangle } from "@lucide/svelte";
  import { app } from "../../lib/app.svelte";
  import { kindLabel } from "../../lib/model/kinds";

  /** `plain` keeps only the symbol. */
  let { kind, plain = false, size = 12 }: { kind: string; plain?: boolean; size?: number } = $props();
  const style = $derived(app.model?.kindStyles.get(kind));
  const SHAPES = { circle: Circle, square: Square, diamond: Diamond, triangle: Triangle, folder: Folder, file: File };
  const Icon = $derived(SHAPES[style?.shape ?? "circle"]);
</script>

<span class="kind inline-flex items-center gap-1.5 text-sm whitespace-nowrap text-muted" title={kind}>
  <Icon class="shrink-0" {size} style={`color:${style?.color ?? "gray"}`} aria-hidden="true" />
  {#if !plain}{app.model ? kindLabel(app.model.profile, kind) : kind}{/if}
</span>
