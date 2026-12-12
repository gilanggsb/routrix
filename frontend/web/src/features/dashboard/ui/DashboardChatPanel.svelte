<script lang="ts">
  import { onMount } from 'svelte';
  import { ChevronDown, ChevronRight, Plus, Send } from '@lucide/svelte';
  import { submitChat, type DashboardState } from '../../auth/logic/session';
  import PillToggle from '../components/PillToggle.svelte';
  import {
    buildChatCompletionRequest,
    loadChatModels,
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

  let modelOptions: SelectableModelOption[] = $state([]);
  let selectedPreset = $state('');
  let modelInput = $state('');
  let compareMode = $state(false);
  let selectedPresetB = $state('');
  let modelInputB = $state('');

  let showSystemPrompt = $state(false);
  let systemPrompt = $state('');
  let userPrompt = $state('');
  let streamEnabled = $state(true);
  let sending = $state(false);

  let playgroundError = $state('');
  let turns: ChatCompletionMessage[] = $state([]);
  let streamingDraft = $state('');
  let replyModel = $state<string | null>(null);
  let replyUsage = $state<ChatUsageSummary | null>(null);

  let playgroundErrorB = $state('');
  let turnsB: ChatCompletionMessage[] = $state([]);
  let streamingDraftB = $state('');
  let replyModelB = $state<string | null>(null);
  let replyUsageB = $state<ChatUsageSummary | null>(null);

  onMount(async () => {
    const loaded = await loadChatModels();
    modelOptions = loaded.options;
    if (loaded.options.length > 0 && !modelInput.trim()) {
      selectedPreset = loaded.options[0].value;
      modelInput = loaded.options[0].value;
    }
    if (loaded.options.length > 1 && !modelInputB.trim()) {
      selectedPresetB = loaded.options[1].value;
      modelInputB = loaded.options[1].value;
    } else if (loaded.options.length > 0 && !modelInputB.trim()) {
      selectedPresetB = loaded.options[0].value;
      modelInputB = loaded.options[0].value;
    }
  });

  function handlePresetChange(event: Event) {
    const target = event.currentTarget as HTMLSelectElement;
    selectedPreset = target.value;
    if (target.value) modelInput = target.value;
  }

  function handlePresetBChange(event: Event) {
    const target = event.currentTarget as HTMLSelectElement;
    selectedPresetB = target.value;
    if (target.value) modelInputB = target.value;
  }

  async function runChat() {
    sessionOverride = 'submitting';
    sessionOverride = await submitChat();
  }

  function clearConversation() {
    turns = [];
    streamingDraft = '';
    replyModel = null;
    replyUsage = null;
    playgroundError = '';

    turnsB = [];
    streamingDraftB = '';
    replyModelB = null;
    replyUsageB = null;
    playgroundErrorB = '';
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
      streamEnabled
    );
    if (!request) {
      return { ok: false, error: 'Enter both a target model/alias/combo and a prompt message.' };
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
    const promptText = userPrompt.trim();
    const primaryReq = buildChatCompletionRequest(
      modelInput,
      promptText,
      systemPrompt,
      turns,
      streamEnabled
    );
    if (!primaryReq) {
      playgroundError = 'Enter both a target model/alias/combo and a prompt message.';
      return;
    }
    if (compareMode && !modelInputB.trim()) {
      playgroundErrorB = 'Select or enter a comparison Model B.';
      return;
    }

    sending = true;
    streamingDraft = '';
    streamingDraftB = '';
    const historyA = [...turns];
    const historyB = [...turnsB];

    try {
      const primaryPromise = runSingleTarget(modelInput, promptText, historyA, (delta) => {
        streamingDraft = delta.content;
        if (delta.model) replyModel = delta.model;
        if (delta.usage) replyUsage = delta.usage;
      });

      const secondaryPromise = compareMode
        ? runSingleTarget(modelInputB, promptText, historyB, (delta) => {
            streamingDraftB = delta.content;
            if (delta.model) replyModelB = delta.model;
            if (delta.usage) replyUsageB = delta.usage;
          })
        : Promise.resolve(null);

      const [resA, resB] = await Promise.all([primaryPromise, secondaryPromise]);

      if (resA.signedOut || resB?.signedOut) {
        sessionOverride = 'signed-out';
        return;
      }

      let anyOk = false;
      if (resA.ok) {
        turns = [
          ...turns,
          { role: 'user', content: promptText },
          { role: 'assistant', content: resA.content ?? '' }
        ];
        streamingDraft = '';
        replyModel = resA.model ?? primaryReq.model;
        replyUsage = resA.usage ?? null;
        anyOk = true;
      } else {
        streamingDraft = '';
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
          anyOk = true;
        } else {
          streamingDraftB = '';
          playgroundErrorB = resB.error ?? 'Gateway request failed unexpectedly.';
        }
      }

      if (anyOk) {
        userPrompt = '';
      }
    } finally {
      sending = false;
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
        {:else if sessionState === 'chat-unavailable'}
          Chat unavailable.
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
        onclick={runChat}
        disabled={sessionState === 'submitting' || sending}
      >
        Try local chat
      </button>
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
    <div class="playground-config-row">
      <div class="rx-field">
        <label for="chat-model-select">Preset (Alias / Combo / Model)</label>
        <select
          id="chat-model-select"
          value={selectedPreset}
          onchange={handlePresetChange}
          disabled={sending}
        >
          <option value="">
            {modelOptions.length > 0 ? 'Select configured target…' : 'No configured targets yet'}
          </option>
          {#each modelOptions as option (option.value)}
            <option value={option.value}>{option.label}</option>
          {/each}
        </select>
      </div>

      <div class="rx-field">
        <label for="chat-model-input">Model</label>
        <input
          id="chat-model-input"
          type="text"
          bind:value={modelInput}
          placeholder="e.g. fast or openai/gpt-4o-mini"
          disabled={sending}
        />
      </div>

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
          <label for="chat-model-b-select">Compare Preset (Model B)</label>
          <select
            id="chat-model-b-select"
            value={selectedPresetB}
            onchange={handlePresetBChange}
            disabled={sending}
          >
            <option value="">
              {modelOptions.length > 0 ? 'Select Model B…' : 'No configured targets yet'}
            </option>
            {#each modelOptions as option (option.value)}
              <option value={option.value}>{option.label}</option>
            {/each}
          </select>
        </div>

        <div class="rx-field">
          <label for="chat-model-b-input">Model B</label>
          <input
            id="chat-model-b-input"
            type="text"
            bind:value={modelInputB}
            placeholder="e.g. claude/sonnet"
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

      <div class="chat-thread">
        {#if turns.length === 0 && streamingDraft === '' && !playgroundError}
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

        {#if streamingDraft !== ''}
          <div class="reply-turn">
            <span class="turn-role">assistant (streaming…)</span>
            <pre class="reply-body">{streamingDraft}</pre>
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

        <div class="chat-thread">
          {#if turnsB.length === 0 && streamingDraftB === '' && !playgroundErrorB}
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

          {#if streamingDraftB !== ''}
            <div class="reply-turn">
              <span class="turn-role">assistant (streaming…)</span>
              <pre class="reply-body">{streamingDraftB}</pre>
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
          rows="2"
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
        <span>{sending ? 'Sending…' : 'Send Chat'}</span>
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
