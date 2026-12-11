<script lang="ts">
  import { Bot, Check, CheckCircle2, Copy, Download, FlaskConical, Plus, Trash2, XCircle } from '@lucide/svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import type { ProviderCardItem, ProviderModelRow } from '../logic/providers-pure';

  interface Props {
    card: ProviderCardItem;
    prefix: string;
    modelRows: ProviderModelRow[];
    connections: ProviderConnection[];
    busy: boolean;
    onaddModel: (modelInput: string) => Promise<boolean>;
    ondeleteModel: (aliasKey: string) => void;
    onimportModels: (connectionId: string) => void;
    ontestModel: (fullModel: string) => Promise<'ok' | 'error'>;
  }

  let {
    card,
    prefix,
    modelRows,
    connections,
    busy,
    onaddModel,
    ondeleteModel,
    onimportModels,
    ontestModel
  }: Props = $props();

  let newModelInput = $state('');
  let copiedKey: string | null = $state(null);
  let testingModel: string | null = $state(null);
  let testStatuses: Record<string, 'ok' | 'error'> = $state({});

  let activeConnection = $derived(connections.find((c) => c.isActive) ?? null);

  async function handleAddSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!newModelInput.trim() || busy) return;
    const ok = await onaddModel(newModelInput);
    if (ok) newModelInput = '';
  }

  async function copyFullModel(fullModel: string) {
    try {
      await navigator.clipboard?.writeText(fullModel);
    } catch {
      // Ignore clipboard failures in restricted contexts
    }
    copiedKey = fullModel;
    setTimeout(() => {
      if (copiedKey === fullModel) copiedKey = null;
    }, 1500);
  }

  async function handleTest(fullModel: string) {
    if (testingModel || busy) return;
    testingModel = fullModel;
    try {
      const outcome = await ontestModel(fullModel);
      testStatuses = { ...testStatuses, [fullModel]: outcome };
    } finally {
      testingModel = null;
    }
  }
</script>

<section class="rx-card" aria-labelledby="available-models-heading">
  <div class="card-header-bar">
    <div class="card-header-title">
      <Bot size={18} class="card-header-icon" />
      <h2 id="available-models-heading">Available Models</h2>
      <span class="rx-badge">{modelRows.length}</span>
    </div>
    <span class="rx-badge redacted">prefix: {prefix}</span>
  </div>

  <p class="rx-muted models-hint">
    Add {card.name} models manually or import them from the <code>/models</code> endpoint.
  </p>

  <form class="models-input-row" onsubmit={handleAddSubmit}>
    <div class="rx-field models-input-field">
      <label for="provider-model-input">Model ID</label>
      <input
        id="provider-model-input"
        type="text"
        bind:value={newModelInput}
        placeholder={card.id === 'claude' || card.node?.type === 'anthropic-compatible' ? 'claude-3-7-sonnet' : 'gpt-4o'}
      />
    </div>
    <div class="models-input-buttons">
      <button
        type="submit"
        class="rx-btn small"
        disabled={!newModelInput.trim() || busy}
      >
        <Plus size={15} />
        <span>Add</span>
      </button>
      <button
        type="button"
        class="rx-btn secondary small"
        disabled={!activeConnection || busy}
        onclick={() => activeConnection && onimportModels(activeConnection.id)}
      >
        <Download size={15} />
        <span>Import from /models</span>
      </button>
    </div>
  </form>

  {#if !activeConnection}
    <p class="rx-muted models-empty-note">Add an active connection to enable importing models.</p>
  {/if}

  {#if modelRows.length === 0}
    <p class="rx-muted models-empty-note">No models registered for this provider yet.</p>
  {:else}
    <div class="model-rows-list">
      {#each modelRows as row (row.fullModel)}
        {@const status = testStatuses[row.fullModel]}
        <div
          class="model-row"
          class:status-ok={status === 'ok'}
          class:status-err={status === 'error'}
          data-model-row={row.fullModel}
        >
          <div class="model-row-main">
            <span class="model-row-icon" class:ok={status === 'ok'} class:err={status === 'error'}>
              {#if status === 'ok'}
                <CheckCircle2 size={17} />
              {:else if status === 'error'}
                <XCircle size={17} />
              {:else}
                <Bot size={17} />
              {/if}
            </span>
            <div class="model-row-meta">
              <div class="model-row-title">
                <strong>{row.id}</strong>
                {#if row.aliasBadge}
                  <span class="rx-badge">alias: {row.aliasBadge}</span>
                {/if}
              </div>
              <div class="model-row-sub">
                <code class="rx-mono model-full-code">{row.fullModel}</code>
                <button
                  type="button"
                  class="rx-icon-btn small"
                  title="Copy routed model ID"
                  aria-label={`Copy ${row.fullModel}`}
                  onclick={() => void copyFullModel(row.fullModel)}
                >
                  {#if copiedKey === row.fullModel}
                    <Check size={14} />
                  {:else}
                    <Copy size={14} />
                  {/if}
                </button>
                <button
                  type="button"
                  class="rx-icon-btn small"
                  title="Test model"
                  aria-label={`Test ${row.fullModel}`}
                  disabled={busy || testingModel === row.fullModel || !activeConnection}
                  onclick={() => void handleTest(row.fullModel)}
                >
                  <FlaskConical size={14} />
                </button>
              </div>
            </div>
          </div>

          <div class="model-row-actions">
            {#if row.aliasKey}
              <button
                type="button"
                class="rx-btn danger small"
                aria-label={`Remove ${row.id}`}
                disabled={busy}
                onclick={() => row.aliasKey && ondeleteModel(row.aliasKey)}
              >
                <Trash2 size={14} />
              </button>
            {:else}
              <span class="rx-badge">Imported</span>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</section>
