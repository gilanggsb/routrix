<script lang="ts">
  import CopyButton from '../components/CopyButton.svelte';
  import { parseMarkdown, type BlockNode } from '../logic/markdown-pure';
  import ChatMarkdown from './ChatMarkdown.svelte';
  import ChatMarkdownInline from './ChatMarkdownInline.svelte';
  import './ChatMarkdown.css';

  interface Props {
    content?: string;
    blocks?: readonly BlockNode[];
  }

  let { content = '', blocks }: Props = $props();

  let renderedBlocks = $derived(blocks ?? parseMarkdown(content));
</script>

<div class="chat-markdown">
  {#each renderedBlocks as block, idx (idx)}
    {#if block.type === 'heading'}
      {#if block.level === 1}
        <h1><ChatMarkdownInline nodes={block.children} /></h1>
      {:else if block.level === 2}
        <h2><ChatMarkdownInline nodes={block.children} /></h2>
      {:else if block.level === 3}
        <h3><ChatMarkdownInline nodes={block.children} /></h3>
      {:else if block.level === 4}
        <h4><ChatMarkdownInline nodes={block.children} /></h4>
      {:else if block.level === 5}
        <h5><ChatMarkdownInline nodes={block.children} /></h5>
      {:else}
        <h6><ChatMarkdownInline nodes={block.children} /></h6>
      {/if}
    {:else if block.type === 'paragraph'}
      <p><ChatMarkdownInline nodes={block.children} /></p>
    {:else if block.type === 'code'}
      <div class="md-code-block">
        <div class="md-code-head">
          <span class="md-code-lang">{block.lang || 'text'}</span>
          <CopyButton
            value={block.value}
            size="sm"
            ariaLabel={block.lang ? `Copy ${block.lang} code block` : 'Copy code block'}
            title="Copy code"
            copiedTitle="Copied"
          />
        </div>
        <pre><code>{block.value}</code></pre>
      </div>
    {:else if block.type === 'blockquote'}
      <blockquote>
        <ChatMarkdown blocks={block.blocks} />
      </blockquote>
    {:else if block.type === 'list'}
      {#if block.ordered}
        <ol start={block.start}>
          {#each block.items as item, itemIdx (itemIdx)}
            <li><ChatMarkdown blocks={item.blocks} /></li>
          {/each}
        </ol>
      {:else}
        <ul>
          {#each block.items as item, itemIdx (itemIdx)}
            <li><ChatMarkdown blocks={item.blocks} /></li>
          {/each}
        </ul>
      {/if}
    {:else if block.type === 'table'}
      <div class="md-table-wrap">
        <table>
          <thead>
            <tr>
              {#each block.header as cell, colIdx (colIdx)}
                <th
                  class:md-align-left={block.alignments[colIdx] === 'left'}
                  class:md-align-center={block.alignments[colIdx] === 'center'}
                  class:md-align-right={block.alignments[colIdx] === 'right'}
                >
                  <ChatMarkdownInline nodes={cell} />
                </th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each block.rows as row, rowIdx (rowIdx)}
              <tr>
                {#each row as cell, colIdx (colIdx)}
                  <td
                    class:md-align-left={block.alignments[colIdx] === 'left'}
                    class:md-align-center={block.alignments[colIdx] === 'center'}
                    class:md-align-right={block.alignments[colIdx] === 'right'}
                  >
                    <ChatMarkdownInline nodes={cell} />
                  </td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else if block.type === 'hr'}
      <hr />
    {/if}
  {/each}
</div>
