<script lang="ts">
  import { onMount } from 'svelte';
  import { BarChart3, ChevronDown, ChevronRight, Plus } from '@lucide/svelte';
  import type { DashboardState } from '../../auth/logic/session';
  import PillToggle from '../components/PillToggle.svelte';
  import SearchableSelect from '../components/SearchableSelect.svelte';
  import { ChatState } from '../state/chat-state.svelte';
  import ChatComposer from './ChatComposer.svelte';
  import ChatThreadPane from './ChatThreadPane.svelte';
  import './DashboardChatPanel.css';

  interface Props {
    initialSessionState?: DashboardState;
  }

  let { initialSessionState = 'authenticated' }: Props = $props();

  const state = new ChatState();
  let usagePanes = $derived<('A' | 'B')[]>(state.compareMode ? ['A', 'B'] : ['A']);
  let sessionState = $derived(state.sessionOverride ?? initialSessionState);

  onMount(() => {
    void state.init();
  });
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
        onclick={state.clearConversation}
        disabled={state.sending}
      >
        <Plus size={14} />
        <span>New Chat</span>
      </button>
    </div>
  </div>

  <!-- Config Card -->
  <section class="rx-card playground-config-card" aria-labelledby="playground-heading">
    <div class="playground-config-row" class:is-compare={state.compareMode}>
      <div class="rx-field">
        <label for="chat-api-key">API key</label>
        <SearchableSelect
          id="chat-api-key"
          bind:value={state.selectedApiKeyId}
          options={state.apiKeySelectOptions}
          placeholder="Select API key…"
          searchPlaceholder="Search API key…"
          emptyMessage="No matching API keys."
          disabled={state.sending}
        />
      </div>

      {#if !state.compareMode}
        <div class="rx-field">
          <label for="chat-model-input">Model</label>
          <SearchableSelect
            id="chat-model-input"
            bind:value={state.modelInput}
            options={state.modelSelectOptions}
            placeholder={state.modelSelectOptions.length > 0 ? 'Select model…' : 'No models configured'}
            searchPlaceholder="Search model, combo, or alias…"
            emptyMessage="No matching models, combos, or aliases."
            disabled={state.sending}
          />
        </div>
      {/if}

      <div class="compare-toggle-wrap">
        <PillToggle
          checked={state.compareMode}
          disabled={state.sending}
          label="Toggle compare mode"
          ontoggle={(next) => (state.compareMode = next)}
        />
        <span class="compare-toggle-text">Compare mode</span>
      </div>
    </div>

    {#if state.compareMode}
      <div class="playground-config-row compare-row">
        <div class="rx-field">
          <label for="chat-model-input">Model A</label>
          <SearchableSelect
            id="chat-model-input"
            bind:value={state.modelInput}
            options={state.modelSelectOptions}
            placeholder={state.modelSelectOptions.length > 0 ? 'Select Model A…' : 'No models configured'}
            searchPlaceholder="Search model, combo, or alias…"
            emptyMessage="No matching models, combos, or aliases."
            disabled={state.sending}
          />
        </div>

        <div class="rx-field">
          <label for="chat-model-b-input">Model B</label>
          <SearchableSelect
            id="chat-model-b-input"
            bind:value={state.modelInputB}
            options={state.modelSelectOptions}
            placeholder={state.modelSelectOptions.length > 0 ? 'Select Model B…' : 'No models configured'}
            searchPlaceholder="Search model, combo, or alias…"
            emptyMessage="No matching models, combos, or aliases."
            disabled={state.sending}
          />
        </div>
      </div>
    {/if}

    <div class="playground-subcontrols">
      <button
        type="button"
        class="system-prompt-toggle"
        aria-expanded={state.showSystemPrompt}
        aria-controls="chat-system-panel"
        onclick={() => (state.showSystemPrompt = !state.showSystemPrompt)}
      >
        {#if state.showSystemPrompt}
          <ChevronDown size={15} />
        {:else}
          <ChevronRight size={15} />
        {/if}
        <span>System prompt</span>
        {#if state.systemPrompt.trim()}
          <span class="rx-badge ok">active</span>
        {/if}
      </button>

      {#if state.chatUsageAccess}
        <div class="usage-attach-group">
          {#each usagePanes as paneKey (paneKey)}
            {@const attached = (paneKey === 'A' ? state.paneA : state.paneB).usageAttached}
            <button
              type="button"
              class="rx-btn secondary small"
              class:is-attached={attached}
              aria-pressed={attached}
              disabled={state.sending}
              onclick={() => state.toggleUsage(paneKey)}
            >
              <BarChart3 size={14} />
              <span>{state.compareMode ? `Usage (${paneKey})` : 'Attach usage'}{attached ? ': on' : ''}</span>
            </button>
          {/each}
        </div>
      {/if}

      <label class="stream-toggle">
        <input id="chat-stream" type="checkbox" bind:checked={state.streamEnabled} disabled={state.sending} />
        <span>Stream response (SSE)</span>
      </label>
    </div>

    {#if state.showSystemPrompt}
      <div id="chat-system-panel" class="rx-field system-prompt-box">
        <label for="chat-system" class="sr-only">System prompt</label>
        <textarea
          id="chat-system"
          rows="3"
          bind:value={state.systemPrompt}
          placeholder="Optional system prompt applied to every message in this session..."
          disabled={state.sending}
        ></textarea>
      </div>
    {/if}
  </section>

  <!-- Chat Stage -->
  <div class="chat-stage" class:compare={state.compareMode}>
    <ChatThreadPane
      modelLabel={state.paneA.replyModel || state.modelInput}
      emptyText="Send a message below to test your configured model, combo, or alias."
      turns={state.paneA.turns}
      pendingPrompt={state.pendingPrompt}
      streamingDraft={state.paneA.streamingDraft}
      streamingReasoning={state.paneA.streamingReasoning}
      failedReply={state.paneA.failedReply}
      failedPrompt={state.paneA.failedPrompt}
      errorMsg={state.paneA.errorMsg}
      usage={state.paneA.usage}
      usageReading={state.paneA.usageReading}
      liveMeta={state.paneA.liveMeta}
      busy={state.sending}
      onApproval={(allow) => state.answerApproval('A', allow)}
    />

    {#if state.compareMode}
      <ChatThreadPane
        modelLabel={state.paneB.replyModel || state.modelInputB}
        emptyText="Comparison responses for Model B will appear here."
        turns={state.paneB.turns}
        pendingPrompt={state.pendingPrompt}
        streamingDraft={state.paneB.streamingDraft}
        streamingReasoning={state.paneB.streamingReasoning}
        failedReply={state.paneB.failedReply}
        failedPrompt={state.paneB.failedPrompt}
        errorMsg={state.paneB.errorMsg}
        usage={state.paneB.usage}
        usageReading={state.paneB.usageReading}
        liveMeta={state.paneB.liveMeta}
        busy={state.sending}
        onApproval={(allow) => state.answerApproval('B', allow)}
      />
    {/if}
  </div>

  <ChatComposer
    bind:value={state.userPrompt}
    streamEnabled={state.streamEnabled}
    disabled={state.sending || sessionState === 'submitting'}
    sending={state.sending}
    onsubmit={state.sendMessage}
    onstop={state.stop}
  />
</div>
