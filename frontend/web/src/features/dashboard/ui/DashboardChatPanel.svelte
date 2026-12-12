<script lang="ts">
  import { onMount } from 'svelte';
  import { ChevronDown, ChevronRight, Plus } from '@lucide/svelte';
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
  import ChatComposer from './ChatComposer.svelte';
  import ChatThreadPane from './ChatThreadPane.svelte';
  import './DashboardChatPanel.css';

  interface Props {
    initialSessionState?: DashboardState;
  }

  interface ChatPaneState {
    turns: ChatCompletionMessage[];
    streamingDraft: string;
    failedPrompt: string;
    errorMsg: string;
    replyModel: string | null;
    usage: ChatUsageSummary | null;
  }

  function createPaneState(): ChatPaneState {
    return {
      turns: [],
      streamingDraft: '',
      failedPrompt: '',
      errorMsg: '',
      replyModel: null,
      usage: null
    };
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

  let paneA = $state(createPaneState());
  let paneB = $state(createPaneState());

  let apiKeySelectOptions: SearchableSelectOption[] = $derived([
    { value: '', label: 'Dashboard Session', meta: 'Unrestricted' },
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
    paneA = createPaneState();
    paneB = createPaneState();
    pendingPrompt = '';
  }

  async function executePaneTurn(
    pane: ChatPaneState,
    targetModel: string,
    promptText: string
  ): Promise<'signed-out' | 'done'> {
    const request = buildChatCompletionRequest(
      targetModel,
      promptText,
      systemPrompt,
      pane.turns,
      streamEnabled,
      selectedApiKeyId
    );
    if (!request) {
      pane.errorMsg = 'Select a target model/combo/alias and enter a prompt message.';
      return 'done';
    }
    try {
      const outcome = await sendGatewayChatAction(request, (delta) => {
        pane.streamingDraft = delta.content;
        if (delta.model) pane.replyModel = delta.model;
        if (delta.usage) pane.usage = delta.usage;
      });
      if (outcome.kind === 'signed-out') return 'signed-out';
      if (outcome.kind === 'error') {
        pane.streamingDraft = '';
        pane.failedPrompt = promptText;
        pane.errorMsg = `Gateway error (${outcome.status}): ${outcome.error}`;
        return 'done';
      }
      pane.turns = [
        ...pane.turns,
        { role: 'user', content: promptText },
        { role: 'assistant', content: outcome.content }
      ];
      pane.streamingDraft = '';
      pane.replyModel = outcome.model ?? request.model;
      pane.usage = outcome.usage;
      return 'done';
    } catch (error) {
      pane.streamingDraft = '';
      pane.failedPrompt = promptText;
      pane.errorMsg =
        error instanceof Error && error.message
          ? `Gateway error: ${error.message}`
          : 'Gateway request failed unexpectedly.';
      return 'done';
    }
  }

  async function sendPlaygroundMessage() {
    paneA.errorMsg = '';
    paneA.failedPrompt = '';
    paneB.errorMsg = '';
    paneB.failedPrompt = '';

    const promptText = userPrompt.trim();
    if (!modelInput.trim() || !promptText) {
      paneA.errorMsg = 'Select a target model/combo/alias and enter a prompt message.';
      return;
    }
    if (compareMode && !modelInputB.trim()) {
      paneB.errorMsg = 'Select a comparison Model B.';
      return;
    }

    sending = true;
    pendingPrompt = promptText;
    userPrompt = '';
    paneA.streamingDraft = '';
    paneB.streamingDraft = '';

    try {
      const results = await Promise.all([
        executePaneTurn(paneA, modelInput, promptText),
        compareMode ? executePaneTurn(paneB, modelInputB, promptText) : Promise.resolve('done')
      ]);
      if (results.includes('signed-out')) {
        sessionOverride = 'signed-out';
      }
    } finally {
      pendingPrompt = '';
      sending = false;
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
    <ChatThreadPane
      modelLabel={paneA.replyModel || modelInput}
      emptyText="Send a message below to test your configured model, combo, or alias."
      turns={paneA.turns}
      {pendingPrompt}
      streamingDraft={paneA.streamingDraft}
      failedPrompt={paneA.failedPrompt}
      errorMsg={paneA.errorMsg}
      usage={paneA.usage}
    />

    {#if compareMode}
      <ChatThreadPane
        modelLabel={paneB.replyModel || modelInputB}
        emptyText="Comparison responses for Model B will appear here."
        turns={paneB.turns}
        {pendingPrompt}
        streamingDraft={paneB.streamingDraft}
        failedPrompt={paneB.failedPrompt}
        errorMsg={paneB.errorMsg}
        usage={paneB.usage}
      />
    {/if}
  </div>

  <ChatComposer
    bind:value={userPrompt}
    {streamEnabled}
    disabled={sending || sessionState === 'submitting'}
    onsubmit={sendPlaygroundMessage}
  />
</div>
