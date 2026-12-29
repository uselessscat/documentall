<script lang="ts">
  import { app, type Model } from "../../lib/app.svelte";
  import type { NodeForm } from "../../lib/editing/editor.svelte";
  import CreateNode from "./CreateNode.svelte";
  import DeleteNode from "./DeleteNode.svelte";
  import EditFields from "./EditFields.svelte";
  import MoveNode from "./MoveNode.svelte";
  import RenameNode from "./RenameNode.svelte";

  let { model, form }: { model: Model; form: NodeForm } = $props();

  const onclose = () => app.editor.close(form);
</script>

{#if form.panel === "edit"}
  <EditFields {model} {form} {onclose} />
{:else if form.panel === "child"}
  <CreateNode {model} creation={form.creation} parent={form.node} lost={form.lost} {onclose} />
{:else if form.panel === "move"}
  <MoveNode {model} {form} {onclose} />
{:else if form.panel === "rename"}
  <RenameNode {form} {onclose} />
{:else}
  <DeleteNode {model} {form} {onclose} />
{/if}
