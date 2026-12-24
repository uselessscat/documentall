<script lang="ts">
  import { app } from "../lib/app.svelte";
  import Badges from "./Badges.svelte";
  import KindTag from "./KindTag.svelte";

  const element = $derived(app.hover ? app.model?.world.elements.get(app.hover.id) : undefined);
  const node = $derived(element ? app.model?.byId.get(element.id) : undefined);
  const WIDTH = 340;
  const left = $derived(Math.max(8, Math.min(app.hover?.rect.left ?? 0, innerWidth - WIDTH - 8)));
  const above = $derived((app.hover?.rect.bottom ?? 0) > innerHeight - 180);
</script>

{#if element && app.hover}
  <div
    class="hover-card"
    role="tooltip"
    style:left={`${left}px`}
    style:width={`${WIDTH}px`}
    style:top={above ? "auto" : `${app.hover.rect.bottom + 6}px`}
    style:bottom={above ? `${innerHeight - app.hover.rect.top + 6}px` : "auto"}
  >
    <div class="row"><strong>{element.name}</strong> <KindTag kind={element.kind} /></div>
    <p>{element.detail}</p>
    {#if node}<div class="row"><Badges {node} compact /></div>{/if}
  </div>
{/if}
