<script lang="ts">
  import { tick } from 'svelte';
  import type { ChatCompletionMessage, ChatUsageSummary } from '../logic/chat';
  import ChatMarkdown from './ChatMarkdown.svelte';

  interface Props {
    modelLabel: string;
    emptyText: string;
    turns: readonly ChatCompletionMessage[];
    pendingPrompt: string;
    streamingDraft: string;
    failedPrompt: string;
    errorMsg: string;
    usage: ChatUsageSummary | null;
  }

  let {
    modelLabel,
    emptyText,
    turns,
    pendingPrompt,
    streamingDraft,
    failedPrompt,
    errorMsg,
    usage
  }: Props = $props();

  let threadEl: HTMLDivElement | undefined = $state();

  $effect(() => {
    void turns.length;
    void pendingPrompt;
    void streamingDraft;
    void failedPrompt;
    void errorMsg;
    void tick().then(() => {
      if (threadEl) threadEl.scrollTop = threadEl.scrollHeight;
    });
  });
</script>

<section class="rx-card chat-pane" aria-live="polite">
  <div class="chat-pane-head">
    <span class="pane-model-tag">
      <span class="rx-dot ok"></span>
      <span>{(modelLabel || 'No model selected').toUpperCase()}</span>
    </span>
    {#if usage}
      <span class="rx-muted pane-tokens">
        {usage.promptTokens} prompt · {usage.completionTokens} completion ({usage.totalTokens} total)
      </span>
    {/if}
  </div>

  <div class="chat-thread" bind:this={threadEl}>
    {#if turns.length === 0 && !pendingPrompt && !failedPrompt && streamingDraft === '' && !errorMsg}
      <p class="rx-muted chat-empty">{emptyText}</p>
    {/if}

    {#each turns as turn, idx (idx)}
      <div class="reply-turn" class:user={turn.role === 'user'}>
        <span class="turn-role">{turn.role}</span>
        {#if turn.role === 'assistant' && turn.content}
          <ChatMarkdown content={turn.content} />
        {:else}
          <pre class="reply-body">{turn.content || '(empty response)'}</pre>
        {/if}
      </div>
    {/each}

    {#if pendingPrompt}
      <div class="reply-turn user">
        <span class="turn-role">user</span>
        <pre class="reply-body">{pendingPrompt}</pre>
      </div>
      {#if streamingDraft !== ''}
        <div class="reply-turn">
          <span class="turn-role">assistant (streaming…)</span>
          <ChatMarkdown content={streamingDraft} />
        </div>
      {:else}
        <div class="reply-turn thinking">
          <span class="turn-role">assistant</span>
          <span class="thinking-indicator">Thinking…</span>
        </div>
      {/if}
    {/if}

    {#if failedPrompt}
      <div class="reply-turn user">
        <span class="turn-role">user</span>
        <pre class="reply-body">{failedPrompt}</pre>
      </div>
    {/if}

    {#if errorMsg}
      <div class="playground-alert" role="alert">{errorMsg}</div>
    {/if}
  </div>
</section>
