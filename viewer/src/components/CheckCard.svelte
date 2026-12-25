<script lang="ts">
  // What a check asks, and the documents that meet it or not.
  import type { Snippet } from "svelte";
  import type { Model } from "../lib/app.svelte";
  import type { CheckAnswer } from "../lib/model/types";
  import type { CheckResult } from "../lib/presentation/checks";
  import CheckMark from "./CheckMark.svelte";
  import CheckRule from "./CheckRule.svelte";
  import KindTag from "./KindTag.svelte";
  import RefLink from "./RefLink.svelte";
  import TypeLink from "./TypeLink.svelte";

  let { model, result, controls }: { model: Model; result: CheckResult; controls: Snippet } = $props();

  /** Documents shown at once in each list; the rest unfold. */
  const SHOWN = 12;
  const { kind, name, state, text, answers, failures, passes, unchecked, others } = $derived(result);
</script>

{#snippet rows(list: CheckAnswer[])}
  <ul class="answers">
    {#each list as { node: id, detail } (id)}
      <li>
        <RefLink {id} />
        {#if detail}<span class="muted small">{detail}</span>{/if}
      </li>
    {/each}
  </ul>
{/snippet}

{#snippet documents(heading: string, list: CheckAnswer[])}
  {#if list.length > 0}
    <section>
    <h3>{heading} ({list.length})</h3>
    {@render rows(list.slice(0, SHOWN))}
    {#if list.length > SHOWN}
      <details>
        <summary>{list.length - SHOWN} more</summary>
        {@render rows(list.slice(SHOWN))}
      </details>
    {/if}
    </section>
  {/if}
{/snippet}

<article class="card full" data-testid="check-card" data-id={result.id}>
  <header class="row spread bar">
    <div class="row">
      <KindTag {kind} />
      <strong class="id">{name}</strong>
    </div>
    <div class="row tools">
      {@render controls()}
    </div>
  </header>
  <div class="body">
    <div class="heading">
      <h2>{text}</h2>
      <div class="row"><CheckMark {name} {state} /></div>
    </div>
    <CheckRule {model} item={result}>
      <dt>Type</dt>
      <dd><TypeLink {model} {kind} /></dd>
      <dt>Asked to</dt>
      <dd>{answers.length - others.length} of {answers.length} {answers.length === 1 ? "document" : "documents"} of the type</dd>
    </CheckRule>
    {@render documents("Fail", failures)}
    {@render documents("Evidence not checked", unchecked)}
    {@render documents("Meet it", passes)}
    {@render documents("Does not apply yet", others)}
  </div>
</article>
