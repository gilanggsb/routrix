<script lang="ts">
  import { onMount } from 'svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import {
    endSession,
    requireSession,
    submitChat,
    type DashboardState
  } from '../../auth/logic/session';
  import {
    buildChatCompletionRequest,
    loadChatModels,
    sendGatewayChatAction,
    type ChatCompletionMessage,
    type ChatUsageSummary,
    type SelectableModelOption
  } from '../logic/chat';
  import { DASHBOARD_NAV_ITEMS } from '../logic/shell';
  import './DashboardChatPanel.css';

  let sessionState: DashboardState = $state('checking');
  let modelOptions: SelectableModelOption[] = $state([]);
  let selectedPreset = $state('');
  let modelInput = $state('');
  let systemPrompt = $state('');
  let userPrompt = $state('');
  let streamEnabled = $state(true);
  let sending = $state(false);
  let playgroundError = $state('');
  let turns: ChatCompletionMessage[] = $state([]);
  let streamingDraft = $state('');
  let replyModel = $state<string | null>(null);
  let replyUsage = $state<ChatUsageSummary | null>(null);

  const chatNavItems = DASHBOARD_NAV_ITEMS.filter((item) => item.href !== APP_ROUTES.chat);

  onMount(async () => {
    sessionState = await requireSession();
    if (sessionState === 'authenticated') {
      const loaded = await loadChatModels();
      modelOptions = loaded.options;
      if (loaded.options.length > 0 && !modelInput.trim()) {
        selectedPreset = loaded.options[0].value;
        modelInput = loaded.options[0].value;
      }
    }
  });

  function handlePresetChange(event: Event) {
    const target = event.currentTarget as HTMLSelectElement;
    selectedPreset = target.value;
    if (target.value) {
      modelInput = target.value;
    }
  }

  async function runChat() {
    sessionState = 'submitting';
    sessionState = await submitChat();
  }

  async function signOut() {
    sessionState = 'submitting';
    sessionState = await endSession();
  }

  function clearConversation() {
    turns = [];
    streamingDraft = '';
    replyModel = null;
    replyUsage = null;
    playgroundError = '';
  }

  async function handlePlaygroundSubmit(event: SubmitEvent) {
    event.preventDefault();
    playgroundError = '';
    const promptText = userPrompt.trim();
    const request = buildChatCompletionRequest(
      modelInput,
      promptText,
      systemPrompt,
      turns,
      streamEnabled
    );
    if (!request) {
      playgroundError = 'Enter both a target model/alias/combo and a prompt message.';
      return;
    }

    sending = true;
    streamingDraft = '';
    try {
      const outcome = await sendGatewayChatAction(request, (delta) => {
        streamingDraft = delta.content;
        if (delta.model) replyModel = delta.model;
        if (delta.usage) replyUsage = delta.usage;
      });

      if (outcome.kind === 'signed-out') {
        sessionState = 'signed-out';
        return;
      }
      if (outcome.kind === 'error') {
        streamingDraft = '';
        playgroundError = `Gateway error (${outcome.status}): ${outcome.error}`;
        return;
      }

      turns = [
        ...turns,
        { role: 'user', content: promptText },
        { role: 'assistant', content: outcome.content }
      ];
      streamingDraft = '';
      userPrompt = '';
      replyModel = outcome.model ?? request.model;
      replyUsage = outcome.usage;
    } catch (error) {
      streamingDraft = '';
      playgroundError =
        error instanceof Error && error.message
          ? `Gateway error: ${error.message}`
          : 'Gateway request failed unexpectedly.';
    } finally {
      sending = false;
    }
  }
</script>

<main class="chat-shell rx-dark-page">
  <section class="chat-card" aria-labelledby="chat-title">
    <p class="eyebrow">Production dashboard</p>
    <h1 id="chat-title">Dashboard chat</h1>
    <p>
      Requests use same-origin cookie authentication and CSRF protection. Test configured providers,
      aliases, or combos below, or run the local auth smoke check.
    </p>

    {#if sessionState === 'authenticated' || sessionState === 'submitting' || sessionState === 'chat-unavailable'}
      <nav class="chat-nav" aria-label="Core workspace">
        {#each chatNavItems as item (item.href)}
          <a href={item.href}>{item.label}</a>
        {/each}
      </nav>
      <div class="actions">
        <button type="button" onclick={runChat} disabled={sessionState === 'submitting' || sending}>
          Try local chat
        </button>
        <button
          class="secondary"
          type="button"
          onclick={signOut}
          disabled={sessionState === 'submitting' || sending}
        >
          Sign out
        </button>
      </div>

      <section class="playground" aria-labelledby="playground-heading">
        <h2 id="playground-heading">Gateway Chat Playground</h2>
        <form class="playground-form" onsubmit={handlePlaygroundSubmit} novalidate>
          <div class="playground-row">
            <div class="field">
              <label for="chat-model-select">Configured alias, combo, or model</label>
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
            <div class="field">
              <label for="chat-model-input">Target model / alias / combo</label>
              <input
                id="chat-model-input"
                type="text"
                bind:value={modelInput}
                placeholder="e.g. fast or openai/gpt-4o-mini"
                disabled={sending}
              />
            </div>
          </div>

          <div class="field">
            <label for="chat-system">System prompt (optional)</label>
            <input
              id="chat-system"
              type="text"
              bind:value={systemPrompt}
              placeholder="You are a helpful assistant."
              disabled={sending}
            />
          </div>

          <div class="field">
            <label for="chat-prompt">Message</label>
            <textarea
              id="chat-prompt"
              rows="3"
              bind:value={userPrompt}
              placeholder="Ask the configured gateway a question…"
              disabled={sending}
            ></textarea>
          </div>

          <div class="playground-controls">
            <label class="stream-toggle">
              <input id="chat-stream" type="checkbox" bind:checked={streamEnabled} disabled={sending} />
              <span>Stream response (SSE)</span>
            </label>
            <div class="playground-actions">
              <button type="submit" disabled={sending || sessionState === 'submitting'}>
                {sending ? 'Sending…' : 'Send Chat'}
              </button>
              {#if turns.length > 0 || streamingDraft !== ''}
                <button
                  class="secondary"
                  type="button"
                  onclick={clearConversation}
                  disabled={sending}
                >
                  Clear chat
                </button>
              {/if}
            </div>
          </div>
        </form>

        {#if playgroundError}
          <div class="playground-alert" role="alert">{playgroundError}</div>
        {/if}

        {#if turns.length > 0 || streamingDraft !== '' || replyModel !== null}
          <div class="playground-reply" aria-live="polite">
            <div class="reply-meta">
              <strong>Conversation</strong>
              {#if replyModel}
                <span>Model: {replyModel}</span>
              {/if}
              {#if replyUsage}
                <span>
                  Tokens: {replyUsage.promptTokens} prompt / {replyUsage.completionTokens} completion
                  ({replyUsage.totalTokens} total)
                </span>
              {/if}
            </div>
            <div class="reply-thread">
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
            </div>
          </div>
        {/if}
      </section>
    {/if}

    <div class="status" role="status" aria-live="polite">
      {#if sessionState === 'checking'}
        <strong>Checking session…</strong>
      {:else if sessionState === 'authenticated'}
        <strong>Authenticated.</strong> Your local session is active.
      {:else if sessionState === 'submitting'}
        <strong>Working…</strong>
      {:else if sessionState === 'chat-unavailable'}
        <strong>Chat unavailable.</strong> No provider was contacted.
      {:else if sessionState === 'auth-unavailable'}
        <strong>Authentication unavailable.</strong> The local server is not configured.
      {:else}
        <strong>Sign in required.</strong>
      {/if}
    </div>
  </section>
</main>
