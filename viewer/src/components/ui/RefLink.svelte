<script lang="ts">
  import { Tooltip } from "bits-ui";
  import Badges from "./Badges.svelte";
  import KindTag from "./KindTag.svelte";
  import { getContext } from "svelte";
  import { app } from "../../lib/app.svelte";

  let {
    id,
    label,
    current = false,
  }: {
    id: string;
    label?: string | undefined;
    /** Its card is the one open next to the link. */
    current?: boolean;
  } = $props();

  /** ID of the card this link is in, when it is in one. */
  const card = getContext<(() => string) | undefined>("card");
  const element = $derived(app.model?.world.elements.get(id));
  const node = $derived(app.model?.byId.get(id));
</script>

{#if element}
  <Tooltip.Root>
    <Tooltip.Trigger
      onclick={(event) => {
        if (!event.ctrlKey && !event.metaKey && !event.shiftKey) app.follow(id, card?.() ?? null);
      }}
    >
      {#snippet child({ props })}
        <a
          {...props}
          class={["ref", label === undefined && "font-mono text-[0.88em]", current && "font-bold text-ink"]}
          aria-current={current ? "true" : undefined}
          href={app.href(id)}
        >
          {label ?? element.name}
        </a>
      {/snippet}
    </Tooltip.Trigger>
    <Tooltip.Portal>
      <Tooltip.Content
        role="tooltip"
        side="bottom"
        sideOffset={6}
        collisionPadding={8}
        class="z-60 w-[min(340px,95vw)] rounded-xl bg-surface p-3 shadow-xl"
      >
        <div class="row"><strong>{element.name}</strong> <KindTag kind={element.kind} /></div>
        {#if node}<div class="row"><Badges {node} /></div>{:else}<p>{element.detail}</p>{/if}
      </Tooltip.Content>
    </Tooltip.Portal>
  </Tooltip.Root>
{:else}
  <span class="font-mono text-[0.88em] text-error">{label ?? id}</span>
{/if}
