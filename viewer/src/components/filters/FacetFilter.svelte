<script lang="ts">
  // The options of one facet, with a search over them. It closes with a click outside.
  import { Check, ChevronDown } from "@lucide/svelte";
  import { Command, Popover } from "bits-ui";
  import { findOptions, type Facet } from "../../lib/search/filters";

  let {
    facet,
    selected,
    onchange,
  }: { facet: Facet; selected: readonly string[]; onchange: (selected: string[]) => void } = $props();

  /** Options on screen; the search reaches the others. */
  const MAX = 100;
  let open = $state(false);
  let query = $state("");
  /** What was chosen when it opened: first in the list, which does not move with each choice. */
  let first = $state.raw<readonly string[]>([]);
  const options = $derived(open ? findOptions(facet, query, first) : []);

  const toggle = (value: string) =>
    onchange(selected.includes(value) ? selected.filter((other) => other !== value) : [...selected, value]);
</script>

<Popover.Root
  bind:open
  onOpenChange={(next) => {
    if (!next) return;
    query = "";
    first = selected;
  }}
>
  <Popover.Trigger
    class={["inline-flex items-center gap-1 px-2.5 py-1", selected.length > 0 && "border-action text-action"]}
  >
    {facet.label}{selected.length > 0 ? ` (${selected.length})` : ""}
    <ChevronDown size={13} aria-hidden="true" />
  </Popover.Trigger>
  <Popover.Portal>
    <Popover.Content
      aria-label={facet.label}
      align="start"
      sideOffset={4}
      collisionPadding={8}
      class="z-60 w-[min(26rem,92vw)] rounded-xl border border-line bg-surface p-2 shadow-lg"
    >
      <Command.Root label={facet.label} shouldFilter={false}>
        <Command.Input class="w-full" aria-label={`Search in ${facet.label}`} placeholder="Search" bind:value={query} />
        <Command.List aria-label={`${facet.label} options`} class="mt-2 max-h-80 overflow-auto">
          <Command.Viewport>
            {#each options.slice(0, MAX) as option (option.value)}
              {const checked = $derived(selected.includes(option.value))}
              <Command.Item
                class="flex cursor-pointer items-center gap-2 rounded-md px-2 py-1 aria-selected:bg-raised"
                value={option.value}
                aria-checked={checked}
                onSelect={() => toggle(option.value)}
              >
                <Check class={["shrink-0 text-action", !checked && "invisible"]} size={14} aria-hidden="true" />
                <span class="min-w-0 wrap-anywhere">{option.label}</span>
                {#if option.hint}<span class="min-w-0 truncate font-mono text-xs text-muted">{option.hint}</span>{/if}
                <span class="ml-auto pl-2 text-muted">{option.count}</span>
              </Command.Item>
            {:else}
              <p class="p-2 text-muted">Nothing matches “{query}”.</p>
            {/each}
            {#if options.length > MAX}<p class="px-2 py-1 text-sm text-muted">
                {options.length - MAX} more: search to find them
              </p>{/if}
          </Command.Viewport>
        </Command.List>
      </Command.Root>
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>
