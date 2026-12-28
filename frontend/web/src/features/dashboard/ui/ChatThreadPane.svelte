<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { ChevronDown, ChevronRight } from '@lucide/svelte';
  import {
    dealiasText,
    truncateLabel,
    type ChatTurn,
    type ChatUsageMeta,
    type ChatUsageSummary
  } from '../logic/chat';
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
    /** A usage-attached request is pending. */
    usageReading?: boolean;
    /** Usage tool data of the pending request. */
    liveMeta?: ChatUsageMeta;
    /** A request is pending, so an approval cannot be answered now. */
    busy?: boolean;
    onApproval?: (allow: boolean) => void;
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
    usage,
    usageReading = false,
    liveMeta = {},
    busy = false,
    onApproval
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
    <button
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
    </button>
    <pre id="{uid}-reasoning-{key}" class="reply-body reply-reasoning-body" hidden={!openReasoning[key]}>{text}</pre>
  </div>
{/snippet}

{#snippet usageChips(meta: ChatUsageMeta, pending: boolean)}
  {#if pending || meta.tools?.length || meta.notices?.length}
    <div class="usage-chips">
      {#if pending && !(meta.tools?.length)}
        <span class="rx-badge usage-chip"><span class="thinking-indicator">Reading usage…</span></span>
      {/if}
      {#each meta.tools ?? [] as tool, i (i)}
        <span class="rx-badge usage-chip" class:ok={tool.status === 'done'} class:off={tool.status === 'error'}>
          {tool.status === 'running' ? 'Reading usage…' : tool.status === 'error' ? 'Usage error' : 'Read usage'}
          · {truncateLabel(tool.name)}
        </span>
      {/each}
      {#each meta.notices ?? [] as notice, i (i)}
        <span class="rx-muted usage-notice">{truncateLabel(notice, 160)}</span>
      {/each}
    </div>
  {/if}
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
        {#if turn.role === 'assistant'}
          {@render usageChips(turn, false)}
        {/if}
        {#if turn.approval}
          {#if turn.content}
            <ChatMarkdown content={dealiasText(turn.content, turn.aliases)} />
          {/if}
          {#if idx === turns.length - 1}
            <div class="usage-approval" role="group" aria-label="Error body request">
              <p class="reply-note">
                Show the model the stored error body of a {truncateLabel(turn.approval.provider)} request
                (status {turn.approval.status})? Secrets stay masked.
              </p>
              <div class="usage-approval-actions">
                <button type="button" class="rx-btn small" disabled={busy} onclick={() => onApproval?.(true)}>
                  Allow
                </button>
                <button type="button" class="rx-btn secondary small" disabled={busy} onclick={() => onApproval?.(false)}>
                  Deny
                </button>
              </div>
            </div>
          {:else}
            <p class="rx-muted reply-note">Error body request not answered.</p>
          {/if}
        {:else if turn.content}
          {#if turn.role === 'assistant'}
            <ChatMarkdown content={dealiasText(turn.content, turn.aliases)} />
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

    <!-- A turn sent again after an approval has no pending prompt, only its reply. -->
    {#if pendingPrompt || streamingDraft || streamingReasoning || usageReading}
      {#if pendingPrompt}
        <div class="reply-turn user">
          <span class="turn-role">user</span>
          <pre class="reply-body">{pendingPrompt}</pre>
        </div>
      {/if}
      {#if streamingDraft !== '' || streamingReasoning !== ''}
        <div class="reply-turn">
          <span class="turn-role">assistant (streaming…)</span>
          {#if streamingReasoning}
            {@render reasoningPanel(turns.length + 1, streamingReasoning)}
          {/if}
          {@render usageChips(liveMeta, usageReading)}
          {#if streamingDraft}
            <ChatMarkdown content={dealiasText(streamingDraft, liveMeta.aliases)} />
          {:else}
            <span class="thinking-indicator">Reasoning…</span>
          {/if}
        </div>
      {:else}
        <div class="reply-turn thinking">
          <span class="turn-role">assistant</span>
          {@render usageChips(liveMeta, usageReading)}
          {#if !usageReading}
            <span class="thinking-indicator">Thinking…</span>
          {/if}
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
