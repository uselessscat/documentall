<script lang="ts">
  // The result of a check, for its type or for one document. Color means result.
  import { Check, CircleHelp, Minus, X } from "@lucide/svelte";
  import type { CheckAnswer } from "../../lib/model/types";
  import { ANSWER_LABELS, STATE_LABELS, type CheckState } from "../../lib/presentation/checks";

  let {
    name,
    state,
    status,
  }: { name: string } & ({ state: CheckState; status?: never } | { status: CheckAnswer["status"]; state?: never }) =
    $props();

  const good = $derived(state === "passes" || status === "met");
  const bad = $derived(state === "fails" || status === "missing" || status === "failed");
  const unchecked = $derived(state === "unchecked" || status === "unchecked");
  const Icon = $derived(good ? Check : bad ? X : unchecked ? CircleHelp : Minus);
  const label = $derived(status ? ANSWER_LABELS[status] : state ? STATE_LABELS[state] : "");
</script>

<span class={["badge", { "bg-error-soft text-error": bad, "bg-success-soft text-success": good }]}>
  <Icon size={12} aria-hidden="true" />
  {name.replaceAll("_", " ")}<span class="sr-only">: {label}</span>
</span>
