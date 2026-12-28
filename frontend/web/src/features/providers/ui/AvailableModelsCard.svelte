<script lang="ts">
  import { Bot, CheckCircle2, Download, FlaskConical, Plus, Trash2, XCircle } from '@lucide/svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import CopyButton from '../../dashboard/components/CopyButton.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import { isProviderLocked, providerActionKey } from '../logic/providers';
  import type { ProviderCardItem, ProviderModelRow } from '../logic/providers-pure';

  interface Props {
    card: ProviderCardItem;
    prefix: string;
    modelRows: ProviderModelRow[];
    connections: ProviderConnection[];
    ui: ActionState;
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
    ui,
    onaddModel,
    ondeleteModel,
    onimportModels,
    ontestModel
  }: Props = $props();

  let newModelInput = $state('');
  let testStatuses: Record<string, 'ok' | 'error'> = $state({});

  let activeConnection = $derived(connections.find((c) => c.isActive) ?? null);
  // Import and delete lock the provider; a model test only locks its own row.
  let locked = $derived(isProviderLocked(ui, card.id));
  let adding = $derived(isPending(ui, 'add:model'));
  let importing = $derived(isPending(ui, providerActionKey(card.id, 'import')));

  async function handleAddSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!newModelInput.trim() || locked || adding) return;
    const ok = await onaddModel(newModelInput);
    if (ok) newModelInput = '';
  }

  async function handleTest(fullModel: string) {
    if (isPending(ui, `test:model:${fullModel}`) || !activeConnection) return;
    const outcome = await ontestModel(fullModel);
    testStatuses = { ...testStatuses, [fullModel]: outcome };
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
      <Button
        type="submit"
        size="sm"
        icon={Plus}
        loading={adding}
        disabled={!newModelInput.trim() || locked}
      >
        Add
      </Button>
      <Button
        variant="secondary"
        size="sm"
        icon={Download}
        loading={importing}
        disabled={!activeConnection || locked}
        onclick={() => activeConnection && onimportModels(activeConnection.id)}
      >
        Import from /models
      </Button>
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
        {@const isTesting = isPending(ui, `test:model:${row.fullModel}`)}
        {@const isDeleting = row.aliasKey ? isPending(ui, `delete:model:${row.aliasKey}`) : false}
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
                <CopyButton
                  value={row.fullModel}
                  size="sm"
                  title="Copy routed model ID"
                  ariaLabel={`Copy ${row.fullModel}`}
                />
                <Button
                  iconOnly
                  size="sm"
                  icon={FlaskConical}
                  loading={isTesting}
                  label={isTesting ? `Testing ${row.fullModel}` : `Test ${row.fullModel}`}
                  disabled={!activeConnection}
                  onclick={() => void handleTest(row.fullModel)}
                />
              </div>
            </div>
          </div>

          <div class="model-row-actions">
            {#if row.aliasKey}
              <Button
                variant="danger"
                size="sm"
                icon={Trash2}
                loading={isDeleting}
                label={`Remove ${row.id}`}
                disabled={locked}
                onclick={() => row.aliasKey && ondeleteModel(row.aliasKey)}
              />
            {:else}
              <span class="rx-badge">Imported</span>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</section>
