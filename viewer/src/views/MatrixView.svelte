<script lang="ts">
  import { ArrowDown, ArrowRight, X } from "@lucide/svelte";
  import { app, type Model } from "../lib/app.svelte";
  import { kindLabel } from "../lib/model/kinds";
  import { connections, type Connection } from "../lib/model/connections";
  import KindTag from "../components/ui/KindTag.svelte";
  import RefLink from "../components/ui/RefLink.svelte";
  import SideCard from "../components/cards/SideCard.svelte";
  import Split from "../components/ui/Split.svelte";

  let { model }: { model: Model } = $props();

  const MAX = 100;
  const all = $derived(connections(model, model.graph));
  const cells = $derived(new Map(all.map((item) => [`${item.from} ${item.to}`, item])));
  const name = (kind: string) => kindLabel(model.profile, kind);
  const sorted = (kinds: string[]) => [...new Set(kinds)].sort((a, b) => name(a).localeCompare(name(b)));
  const rows = $derived(sorted(all.map((item) => item.from)));
  const columns = $derived(sorted(all.map((item) => item.to)));

  const linked = (item: Connection) => item.fromTotal - item.fromMissing.length;
  function percent(item: Connection): string {
    const share = (100 * linked(item)) / item.fromTotal;
    // Never round to a complete or an empty cell what is not.
    return `${share > 99 && share < 100 ? 99 : share < 1 ? "<1" : Math.round(share)}%`;
  }

  const chosen = $derived(
    cells.get(`${app.navigator.route.params.get("from")} ${app.navigator.route.params.get("to")}`),
  );
  const choose = (item: Connection) =>
    app.navigator.setParams({
      ...(item === chosen ? { from: null, to: null } : { from: item.from, to: item.to }),
      open: null,
    });
  /** Followed from the detail, and read below it. */
  const opened = $derived(model.world.elements.get(app.navigator.route.params.get("open") ?? ""));
</script>

{#snippet loners(ids: string[], kind: string)}
  {#if ids.length > 0}
    <h3>{ids.length} {name(kind)} without this link</h3>
    <p class="flex flex-wrap items-center gap-x-3 gap-y-0.5 wrap-anywhere">
      {#each ids.slice(0, MAX) as id (id)}<RefLink {id} current={id === opened?.id} />{/each}
      {#if ids.length > MAX}<span class="text-muted">and {ids.length - MAX} more</span>{/if}
    </p>
  {/if}
{/snippet}

{#snippet grid()}
  <div class="table-scroll matrix min-h-0 p-3">
    <table class="w-auto">
      <thead>
        <tr>
          <th class="border-0 bg-surface px-2.5 py-1.5 align-bottom text-muted [&_svg]:align-middle">
            from <ArrowDown size={12} aria-hidden="true" /> to <ArrowRight size={12} aria-hidden="true" />
          </th>
          {#each columns as kind (kind)}
            <th
              scope="col"
              class={[
                "border-0 bg-surface p-0.5 align-bottom",
                chosen?.to === kind && "[&_.kind]:font-semibold [&_.kind]:text-ink",
              ]}
            >
              <span class="inline-block rotate-180 py-1 [writing-mode:vertical-rl] [&_svg]:rotate-180">
                <KindTag {kind} />
              </span>
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each rows as from (from)}
          <tr>
            <th
              scope="row"
              class={[
                "sticky left-0 border-0 bg-surface px-2.5 py-0",
                chosen?.from === from && "[&_.kind]:font-semibold [&_.kind]:text-ink",
              ]}
            >
              <KindTag kind={from} />
            </th>
            {#each columns as to (to)}
              {const item = $derived(cells.get(`${from} ${to}`))}
              <td class="border-0 p-0.5">
                {#if item}
                  <button
                    class="h-7.5 w-11.5 border-transparent p-0 text-xs text-ink hover:border-ink aria-pressed:border-ink"
                    aria-pressed={item === chosen}
                    aria-label={`${name(from)} to ${name(to)}: ${linked(item)} of ${item.fromTotal}`}
                    title={`${linked(item)} of ${item.fromTotal} ${name(from)} → ${name(to)} (${item.names.join(", ").replaceAll("_", " ")})`}
                    style:--share={`${Math.round((60 * linked(item)) / item.fromTotal)}%`}
                    onclick={() => choose(item)}
                  >
                    {percent(item)}
                  </button>
                {/if}
              </td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/snippet}

{#snippet links(chosen: Connection)}
  <section class="card overflow-auto" data-testid="links">
    <div class="row justify-between">
      <h2 class="row">
        <KindTag kind={chosen.from} />
        <ArrowRight size={14} aria-hidden="true" />
        <KindTag kind={chosen.to} />
      </h2>
      <button class="icon" aria-label="Close detail" onclick={() => choose(chosen)}>
        <X size={14} aria-hidden="true" />
      </button>
    </div>
    <p class="text-muted">{chosen.names.join(", ").replaceAll("_", " ")}</p>
    <p>
      {linked(chosen)} of {chosen.fromTotal}
      {name(chosen.from)}, {chosen.toTotal - chosen.toMissing.length} of
      {chosen.toTotal}
      {name(chosen.to)}
    </p>
    {@render loners(chosen.fromMissing, chosen.from)}
    {#if chosen.to !== chosen.from}{@render loners(chosen.toMissing, chosen.to)}{/if}
    <h3>{chosen.links.size} linked</h3>
    <ul>
      {#each [...chosen.links].slice(0, MAX) as [from, targets] (from)}
        <li class="flex flex-wrap items-center gap-x-3 gap-y-0.5 wrap-anywhere">
          <RefLink id={from} current={from === opened?.id} />
          <ArrowRight size={12} aria-hidden="true" />
          {#each targets as to (to)}<RefLink id={to} current={to === opened?.id} />{/each}
        </li>
      {/each}
    </ul>
    {#if chosen.links.size > MAX}<span class="text-muted">and {chosen.links.size - MAX} more</span>{/if}
  </section>
{/snippet}

{#snippet controls()}
  <button
    class="icon"
    aria-label={`Close ${opened?.name}`}
    title="Close"
    onclick={() => app.navigator.setParams({ open: null })}
  >
    <X size={14} aria-hidden="true" />
  </button>
{/snippet}

{#snippet side()}
  <section class="side relative min-h-0" aria-label="Card">
    {#if opened}<SideCard {model} element={opened} {controls} />{/if}
  </section>
{/snippet}

<h1>Matrix</h1>
<p class="text-muted">
  Each cell is the share of nodes of the row type that link to the column type. Empty means no link at all. Select a
  cell to see which nodes are linked and which are not, and a node to read its card.
</p>
{#if chosen}
  <div class="flex min-h-96 flex-1 flex-col gap-2">
    <Split name="Resize matrix and detail">
      {#snippet first()}{@render grid()}{/snippet}
      {#snippet second()}
        <Split name="Resize detail and card" rows second={opened ? side : undefined}>
          {#snippet first()}{@render links(chosen)}{/snippet}
        </Split>
      {/snippet}
    </Split>
  </div>
{:else}
  {@render grid()}
{/if}
