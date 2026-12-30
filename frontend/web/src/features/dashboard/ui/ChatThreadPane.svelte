<script lang="ts">
  import Button from '../components/Button.svelte';
  import { tick, untrack } from 'svelte';
  import { ChevronDown, ChevronRight } from '@lucide/svelte';
  import {
    dealiasText,
    readingSource,
    truncateLabel,
    type ChatTurn,
    type ChatUsageMeta,
    type ChatUsageSummary
  } from '../logic/chat';
  import ChatMarkdown from './ChatMarkdown.svelte';
  import PrivacyApprovalCard from './PrivacyApprovalCard.svelte';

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
    /** A privacy-attached request is pending. */
    privacyReading?: boolean;
    /** Usage tool data of the pending request. */
    liveMeta?: ChatUsageMeta;
    /** A request is pending, so an approval cannot be answered now. */
    busy?: boolean;
    onApproval?: (allow: boolean) => void;
    /** Usage is attached, so the example prompts ask about usage. */
    usageAttached?: boolean;
    /** Privacy is attached, so the example prompts ask about privacy. */
    privacyAttached?: boolean;
    /** Fill the composer with an example prompt. */
    onExample?: (prompt: string) => void;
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
    privacyReading = false,
    liveMeta = {},
    busy = false,
    onApproval,
    usageAttached = false,
    privacyAttached = false,
    onExample
  }: Props = $props();

  const USAGE_EXAMPLES = [
    'What did I spend this week?',
    'Which model failed most today?',
    'Which API key used the most tokens?'
  ];
  const PRIVACY_EXAMPLES = [
    'What is the privacy firewall for?',
    'How are my privacy settings set now?',
    'How do I hide email addresses from providers?'
  ];
  const GENERIC_EXAMPLES = [
    'Explain what an API gateway does in two sentences.',
    'Write a short haiku about routing.',
    'Reply with OK to test the connection.'
  ];
  const TOOL_STATUS = { running: 'not finished', done: 'done', error: 'failed' } as const;

  let examples = $derived(
    usageAttached ? USAGE_EXAMPLES : privacyAttached ? PRIVACY_EXAMPLES : GENERIC_EXAMPLES
  );
  let pending = $derived(usageReading || privacyReading);
  let failed = $derived(Boolean(errorMsg || failedPrompt || failedReply));
  // Idle (no conversation yet) stays muted.
  let healthy = $derived(
    !failed && Boolean(modelLabel) && (turns.length > 0 || Boolean(pendingPrompt || streamingDraft || pending))
  );

  function liveReading(meta: ChatUsageMeta, waiting: boolean) {
    return readingSource(meta.tools ?? [], waiting && usageReading, waiting && privacyReading);
  }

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

{#snippet toolCard(label: string, tools: NonNullable<ChatUsageMeta['tools']>)}
  {@const errors = tools.filter((tool) => tool.status === 'error').length}
  {#if tools.length}
    <details class="usage-tools">
      <summary>
        Read {label} · {tools.length} {tools.length === 1 ? 'call' : 'calls'}
        {#if errors}<span class="usage-tool-error">· {errors} failed</span>{/if}
      </summary>
      <ul>
        {#each tools as tool, i (i)}
          <li class:usage-tool-error={tool.status === 'error'}>
            {truncateLabel(tool.name)} · {TOOL_STATUS[tool.status]}
          </li>
        {/each}
      </ul>
    </details>
  {/if}
{/snippet}

{#snippet usageChips(meta: ChatUsageMeta, waiting: boolean, live: boolean)}
  {@const tools = meta.tools ?? []}
  {@const reading = live ? liveReading(meta, waiting) : null}
  {#if reading || tools.length || meta.notices?.length}
    <div class="usage-chips">
      {#if reading}
        <span class="thinking-indicator">Reading {reading}…</span>
      {:else}
        {@render toolCard('usage', tools.filter((tool) => !tool.source))}
        {@render toolCard('privacy', tools.filter((tool) => tool.source === 'privacy'))}
      {/if}
      {#each meta.notices ?? [] as notice, i (i)}
        <span class="rx-muted usage-notice">{truncateLabel(notice, 160)}</span>
      {/each}
    </div>
  {/if}
{/snippet}

<section class="rx-card chat-pane">
  <div class="chat-pane-head">
    <span class="pane-model-tag">
      <span class="rx-dot" class:ok={healthy} class:down={failed}></span>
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
      <div class="chat-empty">
        <h3>Try a prompt</h3>
        <p class="rx-muted">{emptyText}</p>
        <div class="chat-examples">
          {#each examples as example (example)}
            <Button variant="secondary" size="sm" class="chat-example" onclick={() => onExample?.(example)}>
              {example}
            </Button>
          {/each}
        </div>
      </div>
    {/if}

    {#each turns as turn, idx (idx)}
      <div class="reply-turn" class:user={turn.role === 'user'}>
        <span class="turn-role">{turn.role}{turn.stopped ? ' (stopped)' : ''}</span>
        {#if turn.reasoning}
          {@render reasoningPanel(idx, turn.reasoning)}
        {/if}
        {#if turn.role === 'assistant'}
          {@render usageChips(turn, false, false)}
        {/if}
        {#if turn.approval}
          {#if turn.content}
            <ChatMarkdown content={dealiasText(turn.content, turn.aliases)} />
          {/if}
          {#if turn.approval.kind === 'privacy'}
            {#if idx === turns.length - 1}
              <PrivacyApprovalCard approval={turn.approval} {busy} onanswer={(allow) => onApproval?.(allow)} />
            {:else}
              <p class="rx-muted reply-note">Privacy change not answered.</p>
            {/if}
          {:else if idx === turns.length - 1}
            <div class="usage-approval" role="group" aria-label="Error body request">
              <p class="usage-approval-title">Share an error message?</p>
              <p class="reply-note">
                The model asked to see the saved error from a {truncateLabel(turn.approval.provider)} request
                (status {turn.approval.status}). Secrets stay hidden.
              </p>
              <div class="usage-approval-actions">
                <Button variant="secondary" size="sm" class="usage-share" disabled={busy} onclick={() => onApproval?.(true)}>
                  Share
                </Button>
                <Button variant="secondary" size="sm" disabled={busy} onclick={() => onApproval?.(false)}>
                  Don't share
                </Button>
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
    {#if pendingPrompt}
      <div class="reply-turn user">
        <span class="turn-role">user</span>
        <pre class="reply-body">{pendingPrompt}</pre>
      </div>
    {/if}

    <!-- Always present, so screen readers announce the reply as it arrives. -->
    <div class="chat-live" aria-live="polite">
      {#if pendingPrompt || streamingDraft || streamingReasoning || pending}
        {#if streamingDraft !== '' || streamingReasoning !== ''}
          <div class="reply-turn">
            <span class="turn-role">assistant (streaming…)</span>
            {#if streamingReasoning}
              {@render reasoningPanel(turns.length + 1, streamingReasoning)}
            {/if}
            {@render usageChips(liveMeta, !streamingDraft, true)}
            {#if streamingDraft}
              <ChatMarkdown content={dealiasText(streamingDraft, liveMeta.aliases)} />
            {:else}
              <span class="thinking-indicator">Reasoning…</span>
            {/if}
          </div>
        {:else}
          <div class="reply-turn thinking">
            <span class="turn-role">assistant</span>
            {@render usageChips(liveMeta, true, true)}
            {#if !liveReading(liveMeta, true)}
              <span class="thinking-indicator">Thinking…</span>
            {/if}
          </div>
        {/if}
      {/if}
    </div>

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
