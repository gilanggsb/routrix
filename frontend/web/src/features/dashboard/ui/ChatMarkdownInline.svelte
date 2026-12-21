<script lang="ts">
  import type { InlineNode } from '../logic/markdown-inline';
  import ChatMarkdownInline from './ChatMarkdownInline.svelte';

  interface Props {
    nodes: readonly InlineNode[];
  }

  let { nodes }: Props = $props();
</script>

{#each nodes as node, idx (idx)}
  {#if node.type === 'text'}
    {node.value}
  {:else if node.type === 'br'}
    <br />
  {:else if node.type === 'code'}
    <code class="md-inline-code">{node.value}</code>
  {:else if node.type === 'strong'}
    <strong><ChatMarkdownInline nodes={node.children} /></strong>
  {:else if node.type === 'em'}
    <em><ChatMarkdownInline nodes={node.children} /></em>
  {:else if node.type === 'del'}
    <del><ChatMarkdownInline nodes={node.children} /></del>
  {:else if node.type === 'link'}
    <a href={node.href} target="_blank" rel="noopener noreferrer">
      <ChatMarkdownInline nodes={node.children} />
    </a>
  {/if}
{/each}
