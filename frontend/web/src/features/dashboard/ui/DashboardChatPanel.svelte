<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { ChevronDown, ChevronRight, Plus, Send } from '@lucide/svelte';
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import type { DashboardState } from '../../auth/logic/session';
  import PillToggle from '../components/PillToggle.svelte';
  import SearchableSelect, {
    type SearchableSelectOption
  } from '../components/SearchableSelect.svelte';
  import {
    buildChatCompletionRequest,
    loadChatApiKeys,
    loadChatModels,
    selectableModelCategory,
    sendGatewayChatAction,
    type ChatCompletionMessage,
    type ChatUsageSummary,
    type SelectableModelOption
  } from '../logic/chat';
  import './DashboardChatPanel.css';

  interface Props {
    initialSessionState?: DashboardState;
  }

  let { initialSessionState = 'authenticated' }: Props = $props();

  let sessionOverride = $state<DashboardState | null>(null);
  let sessionState = $derived(sessionOverride ?? initialSessionState);

  let apiKeys: ApiKeyMeta[] = $state([]);
  let selectedApiKeyId = $state('');
  let modelOptions: SelectableModelOption[] = $state([]);
  let modelInput = $state('');
  let compareMode = $state(false);
  let modelInputB = $state('');

  let showSystemPrompt = $state(false);
  let systemPrompt = $state('');
  let userPrompt = $state('');
  let streamEnabled = $state(true);
  let sending = $state(false);
  let pendingPrompt = $state('');

  let playgroundError = $state('');
  let failedPrompt = $state('');
  let turns: ChatCompletionMessage[] = $state([]);
  let streamingDraft = $state('');
  let replyModel = $state<string | null>(null);
  let replyUsage = $state<ChatUsageSummary | null>(null);

  let playgroundErrorB = $state('');
  let failedPromptB = $state('');
  let turnsB: ChatCompletionMessage[] = $state([]);
  let streamingDraftB = $state('');
  let replyModelB = $state<string | null>(null);
  let replyUsageB = $state<ChatUsageSummary | null>(null);

  let threadElA: HTMLDivElement | undefined = $state();
  let threadElB: HTMLDivElement | undefined = $state();

  let apiKeySelectOptions: SearchableSelectOption[] = $derived([
    {
      value: '',
      label: 'Dashboard Session',
      meta: 'Unrestricted'
    },
    ...apiKeys.map((key) => ({
      value: key.id,
      label: key.name,
      meta: key.accessRestricted ? 'Restricted' : 'Full Access'
    }))
  ]);

  let modelSelectOptions: SearchableSelectOption[] = $derived(
    modelOptions.map((opt) => ({
      value: opt.value,
      label: opt.label,
      meta: selectableModelCategory(opt)
    }))
  );

  async function scrollThreadsToBottom() {
    await tick();
    if (threadElA) threadElA.scrollTop = threadElA.scrollHeight;
    if (threadElB) threadElB.scrollTop = threadElB.scrollHeight;
  }

  onMount(async () => {
    const [loadedModels, loadedKeys] = await Promise.all([loadChatModels(), loadChatApiKeys()]);
    modelOptions = loadedModels.options;
    apiKeys = loadedKeys;

    if (loadedModels.options.length > 0 && !modelInput.trim()) {
      modelInput = loadedModels.options[0].value;
    }
    if (loadedModels.options.length > 1 && !modelInputB.trim()) {
      modelInputB = loadedModels.options[1].value;
    } else if (loadedModels.options.length > 0 && !modelInputB.trim()) {
      modelInputB = loadedModels.options[0].value;
    }
  });

  function clearConversation() {
    turns = [];
    streamingDraft = '';
    replyModel = null;
    replyUsage = null;
    playgroundError = '';
    failedPrompt = '';

    turnsB = [];
    streamingDraftB = '';
    replyModelB = null;
    replyUsageB = null;
    playgroundErrorB = '';
    failedPromptB = '';
    pendingPrompt = '';
  }

  async function runSingleTarget(
    targetModel: string,
    promptText: string,
    history: ChatCompletionMessage[],
    onDelta: (d: { content: string; model: string | null; usage: ChatUsageSummary | null }) => void
  ): Promise<{
    ok: boolean;
    signedOut?: boolean;
    content?: string;
    model?: string | null;
    usage?: ChatUsageSummary | null;
    error?: string;
  }> {
    const request = buildChatCompletionRequest(
      targetModel,
      promptText,
      systemPrompt,
      history,
      streamEnabled,
      selectedApiKeyId
    );
    if (!request) {
      return { ok: false, error: 'Select a target model/combo/alias and enter a prompt message.' };
    }
    try {
      const outcome = await sendGatewayChatAction(request, onDelta);
      if (outcome.kind === 'signed-out') {
        return { ok: false, signedOut: true };
      }
      if (outcome.kind === 'error') {
        return { ok: false, error: `Gateway error (${outcome.status}): ${outcome.error}` };
      }
      return {
        ok: true,
        content: outcome.content,
        model: outcome.model ?? request.model,
        usage: outcome.usage
      };
    } catch (error) {
      return {
        ok: false,
        error:
          error instanceof Error && error.message
            ? `Gateway error: ${error.message}`
            : 'Gateway request failed unexpectedly.'
      };
    }
  }

  async function sendPlaygroundMessage() {
    playgroundError = '';
    playgroundErrorB = '';
    failedPrompt = '';
    failedPromptB = '';
    const promptText = userPrompt.trim();
    const primaryReq = buildChatCompletionRequest(
      modelInput,
      promptText,
      systemPrompt,
      turns,
      streamEnabled,
      selectedApiKeyId
    );
    if (!primaryReq) {
      playgroundError = 'Select a target model/combo/alias and enter a prompt message.';
      void scrollThreadsToBottom();
      return;
    }
    if (compareMode && !modelInputB.trim()) {
      playgroundErrorB = 'Select a comparison Model B.';
      void scrollThreadsToBottom();
      return;
    }

    sending = true;
    pendingPrompt = promptText;
    userPrompt = '';
    streamingDraft = '';
    streamingDraftB = '';
    const historyA = [...turns];
    const historyB = [...turnsB];
    void scrollThreadsToBottom();

    try {
      const primaryPromise = runSingleTarget(modelInput, promptText, historyA, (delta) => {
        streamingDraft = delta.content;
        if (delta.model) replyModel = delta.model;
        if (delta.usage) replyUsage = delta.usage;
        void scrollThreadsToBottom();
      });

      const secondaryPromise = compareMode
        ? runSingleTarget(modelInputB, promptText, historyB, (delta) => {
            streamingDraftB = delta.content;
            if (delta.model) replyModelB = delta.model;
            if (delta.usage) replyUsageB = delta.usage;
            void scrollThreadsToBottom();
          })
        : Promise.resolve(null);

      const [resA, resB] = await Promise.all([primaryPromise, secondaryPromise]);

      if (resA.signedOut || resB?.signedOut) {
        sessionOverride = 'signed-out';
        return;
      }

      if (resA.ok) {
        turns = [
          ...turns,
          { role: 'user', content: promptText },
          { role: 'assistant', content: resA.content ?? '' }
        ];
        streamingDraft = '';
        replyModel = resA.model ?? primaryReq.model;
        replyUsage = resA.usage ?? null;
      } else {
        streamingDraft = '';
        failedPrompt = promptText;
        playgroundError = resA.error ?? 'Gateway request failed unexpectedly.';
      }

      if (compareMode && resB) {
        if (resB.ok) {
          turnsB = [
            ...turnsB,
            { role: 'user', content: promptText },
            { role: 'assistant', content: resB.content ?? '' }
          ];
          streamingDraftB = '';
          replyModelB = resB.model ?? modelInputB.trim();
          replyUsageB = resB.usage ?? null;
        } else {
          streamingDraftB = '';
          failedPromptB = promptText;
          playgroundErrorB = resB.error ?? 'Gateway request failed unexpectedly.';
        }
      }
    } finally {
      pendingPrompt = '';
      sending = false;
      void scrollThreadsToBottom();
    }
  }

  async function handlePlaygroundSubmit(event: SubmitEvent) {
    event.preventDefault();
    await sendPlaygroundMessage();
  }

  function handlePromptKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      if (!sending && sessionState !== 'submitting') {
        void sendPlaygroundMessage();
      }
    }
  }
</script>

<div class="chat-playground">
  <div class="playground-topbar">
    <div class="playground-topbar-left">
      <h2 id="playground-heading" class="playground-section-title">Gateway Chat Playground</h2>
      <div class="playground-session-pill rx-badge" role="status" aria-live="polite">
        {#if sessionState === 'checking'}
          Checking session…
        {:else if sessionState === 'authenticated'}
          Authenticated.
        {:else if sessionState === 'submitting'}
          Working…
        {:else if sessionState === 'auth-unavailable'}
          Authentication unavailable.
        {:else}
          Sign in required.
        {/if}
      </div>
    </div>

    <div class="playground-topbar-actions">
      <button
        class="rx-btn secondary small"
        type="button"
        onclick={clearConversation}
        disabled={sending}
      >
        <Plus size={14} />
        <span>New Chat</span>
      </button>
    </div>
  </div>

  <!-- Config Card -->
  <section class="rx-card playground-config-card" aria-labelledby="playground-heading">
    <div class="playground-config-row" class:is-compare={compareMode}>
      <div class="rx-field">
        <label for="chat-api-key">API key</label>
        <SearchableSelect
          id="chat-api-key"
          bind:value={selectedApiKeyId}
          options={apiKeySelectOptions}
          placeholder="Select API key…"
          searchPlaceholder="Search API key…"
          emptyMessage="No matching API keys."
          disabled={sending}
        />
      </div>

      {#if !compareMode}
        <div class="rx-field">
          <label for="chat-model-input">Model</label>
          <SearchableSelect
            id="chat-model-input"
            bind:value={modelInput}
            options={modelSelectOptions}
            placeholder={modelSelectOptions.length > 0 ? 'Select model…' : 'No models configured'}
            searchPlaceholder="Search model, combo, or alias…"
            emptyMessage="No matching models, combos, or aliases."
            disabled={sending}
          />
        </div>
      {/if}

      <div class="compare-toggle-wrap">
        <PillToggle
          checked={compareMode}
          disabled={sending}
          label="Toggle compare mode"
          ontoggle={(next) => (compareMode = next)}
        />
        <span class="compare-toggle-text">Compare mode</span>
      </div>
    </div>

    {#if compareMode}
      <div class="playground-config-row compare-row">
        <div class="rx-field">
          <label for="chat-model-input">Model A</label>
          <SearchableSelect
            id="chat-model-input"
            bind:value={modelInput}
            options={modelSelectOptions}
            placeholder={modelSelectOptions.length > 0 ? 'Select Model A…' : 'No models configured'}
            searchPlaceholder="Search model, combo, or alias…"
            emptyMessage="No matching models, combos, or aliases."
            disabled={sending}
          />
        </div>

        <div class="rx-field">
          <label for="chat-model-b-input">Model B</label>
          <SearchableSelect
            id="chat-model-b-input"
            bind:value={modelInputB}
            options={modelSelectOptions}
            placeholder={modelSelectOptions.length > 0 ? 'Select Model B…' : 'No models configured'}
            searchPlaceholder="Search model, combo, or alias…"
            emptyMessage="No matching models, combos, or aliases."
            disabled={sending}
          />
        </div>
      </div>
    {/if}

    <div class="playground-subcontrols">
      <button
        type="button"
        class="system-prompt-toggle"
        aria-expanded={showSystemPrompt}
        aria-controls="chat-system-panel"
        onclick={() => (showSystemPrompt = !showSystemPrompt)}
      >
        {#if showSystemPrompt}
          <ChevronDown size={15} />
        {:else}
          <ChevronRight size={15} />
        {/if}
        <span>System prompt</span>
        {#if systemPrompt.trim()}
          <span class="rx-badge ok">active</span>
        {/if}
      </button>

      <label class="stream-toggle">
        <input id="chat-stream" type="checkbox" bind:checked={streamEnabled} disabled={sending} />
        <span>Stream response (SSE)</span>
      </label>
    </div>

    {#if showSystemPrompt}
      <div id="chat-system-panel" class="rx-field system-prompt-box">
        <label for="chat-system" class="sr-only">System prompt</label>
        <textarea
          id="chat-system"
          rows="3"
          bind:value={systemPrompt}
          placeholder="Optional system prompt applied to every message in this session..."
          disabled={sending}
        ></textarea>
      </div>
    {/if}
  </section>

  <!-- Chat Stage -->
  <div class="chat-stage" class:compare={compareMode}>
    <section class="rx-card chat-pane" aria-live="polite">
      <div class="chat-pane-head">
        <span class="pane-model-tag">
          <span class="rx-dot ok"></span>
          <span>{(replyModel || modelInput || 'No model selected').toUpperCase()}</span>
        </span>
        {#if replyUsage}
          <span class="rx-muted pane-tokens">
            {replyUsage.promptTokens} prompt · {replyUsage.completionTokens} completion ({replyUsage.totalTokens} total)
          </span>
        {/if}
      </div>

      <div class="chat-thread" bind:this={threadElA}>
        {#if turns.length === 0 && !pendingPrompt && !failedPrompt && streamingDraft === '' && !playgroundError}
          <p class="rx-muted chat-empty">
            Send a message below to test your configured model, combo, or alias.
          </p>
        {/if}

        {#each turns as turn, idx (idx)}
          <div class="reply-turn" class:user={turn.role === 'user'}>
            <span class="turn-role">{turn.role}</span>
            <pre class="reply-body">{turn.content || '(empty response)'}</pre>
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
              <pre class="reply-body">{streamingDraft}</pre>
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

        {#if playgroundError}
          <div class="playground-alert" role="alert">{playgroundError}</div>
        {/if}
      </div>
    </section>

    {#if compareMode}
      <section class="rx-card chat-pane" aria-live="polite">
        <div class="chat-pane-head">
          <span class="pane-model-tag">
            <span class="rx-dot ok"></span>
            <span>{(replyModelB || modelInputB || 'No model selected').toUpperCase()}</span>
          </span>
          {#if replyUsageB}
            <span class="rx-muted pane-tokens">
              {replyUsageB.promptTokens} prompt · {replyUsageB.completionTokens} completion ({replyUsageB.totalTokens} total)
            </span>
          {/if}
        </div>

        <div class="chat-thread" bind:this={threadElB}>
          {#if turnsB.length === 0 && !pendingPrompt && !failedPromptB && streamingDraftB === '' && !playgroundErrorB}
            <p class="rx-muted chat-empty">
              Comparison responses for Model B will appear here.
            </p>
          {/if}

          {#each turnsB as turn, idx (idx)}
            <div class="reply-turn" class:user={turn.role === 'user'}>
              <span class="turn-role">{turn.role}</span>
              <pre class="reply-body">{turn.content || '(empty response)'}</pre>
            </div>
          {/each}

          {#if pendingPrompt}
            <div class="reply-turn user">
              <span class="turn-role">user</span>
              <pre class="reply-body">{pendingPrompt}</pre>
            </div>
            {#if streamingDraftB !== ''}
              <div class="reply-turn">
                <span class="turn-role">assistant (streaming…)</span>
                <pre class="reply-body">{streamingDraftB}</pre>
              </div>
            {:else}
              <div class="reply-turn thinking">
                <span class="turn-role">assistant</span>
                <span class="thinking-indicator">Thinking…</span>
              </div>
            {/if}
          {/if}

          {#if failedPromptB}
            <div class="reply-turn user">
              <span class="turn-role">user</span>
              <pre class="reply-body">{failedPromptB}</pre>
            </div>
          {/if}

          {#if playgroundErrorB}
            <div class="playground-alert" role="alert">{playgroundErrorB}</div>
          {/if}
        </div>
      </section>
    {/if}
  </div>

  <!-- Bottom Composer -->
  <form class="rx-card chat-composer-card" onsubmit={handlePlaygroundSubmit} novalidate>
    <div class="composer-row">
      <div class="rx-field composer-field">
        <label for="chat-prompt" class="sr-only">Message</label>
        <textarea
          id="chat-prompt"
          rows="1"
          bind:value={userPrompt}
          onkeydown={handlePromptKeydown}
          placeholder="Type a message... (Enter to send, Shift+Enter for new line)"
          disabled={sending}
        ></textarea>
      </div>
      <button
        class="rx-btn composer-send-btn"
        type="submit"
        disabled={sending || sessionState === 'submitting'}
      >
        <Send size={15} />
        <span>Send Chat</span>
      </button>
    </div>
  </form>

  <div class="playground-tip-bar">
    <span class="rx-badge">tip</span>
    <span class="rx-muted">
      {streamEnabled
        ? 'Streaming active. Requests route through configured Routrix providers, combos, and aliases.'
        : 'Streaming disabled. Waiting for full completion response.'}
    </span>
  </div>
</div>
