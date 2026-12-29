<script lang="ts">
  import type { Block } from "../../lib/presentation/formats/format";
  import Blocks from "./Blocks.svelte";
  import CopyButton from "../ui/CopyButton.svelte";
  import InlineText from "./InlineText.svelte";

  let { blocks }: { blocks: Block[] } = $props();
</script>

{#each blocks as block, index (index)}
  {#if block.type === "code"}
    <div class="code-block min-w-0 rounded-md bg-raised">
      <div class="flex items-center justify-end pt-1 pr-1.5 pl-2.5">
        {#if block.language}<span class="mr-auto text-sm text-muted">{block.language}</span>{/if}
        <CopyButton text={block.text} label="Copy code" />
      </div>
      <pre class="overflow-x-auto px-2.5 pt-1 pb-2.5">{block.text}</pre>
    </div>
  {:else if block.type === "list"}
    <svelte:element
      this={block.ordered ? "ol" : "ul"}
      class={block.ordered ? "list-decimal pl-6" : "list-disc pl-5"}
      start={block.ordered ? block.start : undefined}
    >
      {#each block.items as item, position (position)}
        <li class={["not-first:mt-1", item.checked !== undefined && "-ml-5 flex items-baseline gap-2"]}>
          {#if item.checked !== undefined}
            <input type="checkbox" checked={item.checked} disabled aria-label={item.checked ? "Done" : "Pending"} />
          {/if}
          <div class="flex flex-col gap-1"><Blocks blocks={item.blocks} /></div>
        </li>
      {/each}
    </svelte:element>
  {:else if block.type === "heading"}
    <p
      class="font-semibold whitespace-pre-line data-[level=1]:text-[1.15em] data-[level=2]:text-[1.07em]"
      role="heading"
      aria-level={Math.min(block.level + 3, 6)}
      data-level={block.level}
    >
      <InlineText inline={block.inline} />
    </p>
  {:else if block.type === "quote"}
    <blockquote class="m-0 flex flex-col gap-1 border-l-3 border-line pl-3 text-muted">
      <Blocks blocks={block.blocks} />
    </blockquote>
  {:else if block.type === "table"}
    <div class="overflow-x-auto">
      <table>
        <thead>
          <tr>
            {#each block.header as cell, column (column)}
              <th class="static" style:text-align={block.align[column]}><InlineText inline={cell} /></th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each block.rows as row, position (position)}
            <tr>
              {#each row as cell, column (column)}
                <td style:text-align={block.align[column]}><InlineText inline={cell} /></td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else if block.type === "rule"}
    <hr class="m-0 w-full border-0 border-t border-line" />
  {:else}
    <p class={block.type === "verbatim" ? "whitespace-pre-wrap" : "whitespace-pre-line"}>
      <InlineText inline={block.inline} />
    </p>
  {/if}
{/each}
