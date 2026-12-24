<script lang="ts">
  import type { Block } from "../lib/presentation/formats/format";
  import Blocks from "./Blocks.svelte";
  import CopyButton from "./CopyButton.svelte";
  import InlineText from "./InlineText.svelte";

  let { blocks }: { blocks: Block[] } = $props();
</script>

{#each blocks as block, index (index)}
  {#if block.type === "code"}
    <div class="code-block">
      <div class="code-bar">
        {#if block.language}<span class="muted small">{block.language}</span>{/if}
        <CopyButton text={block.text} label="Copy code" />
      </div>
      <pre>{block.text}</pre>
    </div>
  {:else if block.type === "list"}
    <svelte:element this={block.ordered ? "ol" : "ul"} start={block.ordered ? block.start : undefined}>
      {#each block.items as item, position (position)}
        <li class={{ task: item.checked !== undefined }}>
          {#if item.checked !== undefined}
            <input type="checkbox" checked={item.checked} disabled aria-label={item.checked ? "Done" : "Pending"} />
          {/if}
          <div><Blocks blocks={item.blocks} /></div>
        </li>
      {/each}
    </svelte:element>
  {:else if block.type === "heading"}
    <p class="heading" role="heading" aria-level={Math.min(block.level + 3, 6)} data-level={block.level}>
      <InlineText inline={block.inline} />
    </p>
  {:else if block.type === "quote"}
    <blockquote><Blocks blocks={block.blocks} /></blockquote>
  {:else if block.type === "table"}
    <div class="table-block">
      <table>
        <thead>
          <tr>
            {#each block.header as cell, column (column)}
              <th style:text-align={block.align[column]}><InlineText inline={cell} /></th>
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
    <hr />
  {:else}
    <p class={{ verbatim: block.type === "verbatim" }}><InlineText inline={block.inline} /></p>
  {/if}
{/each}
