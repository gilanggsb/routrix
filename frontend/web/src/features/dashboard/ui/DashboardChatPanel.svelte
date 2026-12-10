<script lang="ts">
  import { onMount } from 'svelte';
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
    type ChatUsageSummary,
    type SelectableModelOption
  } from '../logic/chat';
  import './DashboardChatPanel.css';

  let sessionState: DashboardState = $state('checking');
  let modelOptions: SelectableModelOption[] = $state([]);
  let selectedPreset = $state('');
  let modelInput = $state('');
  let systemPrompt = $state('');
  let userPrompt = $state('');
  let sending = $state(false);
  let playgroundError = $state('');
  let replyContent = $state('');
  let replyModel = $state<string | null>(null);
  let replyUsage = $state<ChatUsageSummary | null>(null);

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

  async function handlePlaygroundSubmit(event: SubmitEvent) {
    event.preventDefault();
    playgroundError = '';
    const request = buildChatCompletionRequest(modelInput, userPrompt, systemPrompt);
    if (!request) {
      playgroundError = 'Enter both a target model/alias/combo and a prompt message.';
      return;
    }

    sending = true;
    const outcome = await sendGatewayChatAction(request);
    sending = false;

    if (outcome.kind === 'signed-out') {
      sessionState = 'signed-out';
      return;
    }
    if (outcome.kind === 'error') {
      replyContent = '';
      replyModel = null;
      replyUsage = null;
      playgroundError = `Gateway error (${outcome.status}): ${outcome.error}`;
      return;
    }

    replyContent = outcome.content;
    replyModel = outcome.model ?? request.model;
    replyUsage = outcome.usage;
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
        <a href="/dashboard">Overview</a>
        <a href="/dashboard/providers">Providers</a>
        <a href="/dashboard/keys">API Keys</a>
        <a href="/dashboard/models">Models &amp; Combos</a>
        <a href="/dashboard/proxy-pools">Proxy Pools</a>
        <a href="/dashboard/usage">Usage</a>
        <a href="/dashboard/settings">Settings</a>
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

          <div class="playground-actions">
            <button type="submit" disabled={sending || sessionState === 'submitting'}>
              {sending ? 'Sending…' : 'Send Chat'}
            </button>
          </div>
        </form>

        {#if playgroundError}
          <div class="playground-alert" role="alert">{playgroundError}</div>
        {/if}

        {#if replyContent !== '' || replyModel !== null}
          <div class="playground-reply" aria-live="polite">
            <div class="reply-meta">
              <strong>Assistant reply</strong>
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
            <pre class="reply-body">{replyContent || '(empty response)'}</pre>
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
