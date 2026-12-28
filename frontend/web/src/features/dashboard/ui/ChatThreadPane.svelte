<script lang="ts">
  import Button from '../components/Button.svelte';
  import { tick, untrack } from 'svelte';
  import { ChevronDown, ChevronRight } from '@lucide/svelte';
  import type { ChatTurn, ChatUsageSummary } from '../logic/chat';
  import ChatMarkdown from './ChatMarkdown.svelte';

  interface Props {
    modelLabel: string;
    emptyText: string;
    turns: readonly ChatTurn[];
    pendingPrompt: string;
    streamingDraft: string;
    streamingReasoning: string;
    failedPrompt: string;
    failedReply: { content: string; reasoning: string } | null;
    errorMsg: string;
    usage: ChatUsageSummary | null;
  }

  let {
    modelLabel,
    emptyText,
    turns,
    pendingPrompt,
    streamingDraft,
    streamingReasoning,
    failedPrompt,
    failedReply,
    errorMsg,
    usage
  }: Props = $props();

  let threadEl: HTMLDivElement | undefined = $state();

  const uid = $props.id();
  // Reasoning panels start closed. Keyed by the turn index, so a panel opened
  // while streaming stays open once the turn is complete.
  let openReasoning = $state<Record<number, boolean>>({});

  $effect(() => {
    if (pendingPrompt) untrack(() => delete openReasoning[turns.length + 1]);
  });

  $effect(() => {
    void turns.length;
    void pendingPrompt;
    void streamingDraft;
    void streamingReasoning;
    void failedPrompt;
    void errorMsg;
    void tick().then(() => {
      if (threadEl) threadEl.scrollTop = threadEl.scrollHeight;
    });
  });
</script>

{#snippet reasoningPanel(key: number, text: string)}
  <div class="reply-reasoning">
    <Button
      unstyled
      type="button"
      class="system-prompt-toggle"
      aria-expanded={openReasoning[key] === true}
      aria-controls="{uid}-reasoning-{key}"
      onclick={() => (openReasoning[key] = !openReasoning[key])}
    >
      {#if openReasoning[key]}
        <ChevronDown size={15} />
      {:else}
        <ChevronRight size={15} />
      {/if}
      <span>Reasoning</span>
    </Button>
    <pre id="{uid}-reasoning-{key}" class="reply-body reply-reasoning-body" hidden={!openReasoning[key]}>{text}</pre>
  </div>
{/snippet}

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
        <span class="turn-role">{turn.role}{turn.stopped ? ' (stopped)' : ''}</span>
        {#if turn.reasoning}
          {@render reasoningPanel(idx, turn.reasoning)}
        {/if}
        {#if turn.content}
          {#if turn.role === 'assistant'}
            <ChatMarkdown content={turn.content} />
          {:else}
            <pre class="reply-body">{turn.content}</pre>
          {/if}
        {:else if turn.reasoning}
          <p class="rx-muted reply-note">The model returned reasoning but no answer.</p>
        {:else}
          <pre class="reply-body">(empty response)</pre>
        {/if}
      </div>
    {/each}

    {#if pendingPrompt}
      <div class="reply-turn user">
        <span class="turn-role">user</span>
        <pre class="reply-body">{pendingPrompt}</pre>
      </div>
      {#if streamingDraft !== '' || streamingReasoning !== ''}
        <div class="reply-turn">
          <span class="turn-role">assistant (streaming…)</span>
          {#if streamingReasoning}
            {@render reasoningPanel(turns.length + 1, streamingReasoning)}
          {/if}
          {#if streamingDraft}
            <ChatMarkdown content={streamingDraft} />
          {:else}
            <span class="thinking-indicator">Reasoning…</span>
          {/if}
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

    {#if failedReply}
      <div class="reply-turn">
        <span class="turn-role">assistant (incomplete)</span>
        {#if failedReply.reasoning}
          {@render reasoningPanel(turns.length + 1, failedReply.reasoning)}
        {/if}
        {#if failedReply.content}
          <pre class="reply-body">{failedReply.content}</pre>
        {/if}
      </div>
    {/if}

    {#if errorMsg}
      <div class="playground-alert" role="alert">{errorMsg}</div>
    {/if}
  </div>
</section>
