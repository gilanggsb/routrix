<script lang="ts">
  import { Activity, ArrowLeft, Pencil, Plus, RefreshCw, Server, Trash2 } from '@lucide/svelte';
  import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
  import type {
    ConnectionTestResults,
    ModelMetaMap,
    ProviderCardItem,
    ProviderModelRow
  } from '../logic/providers-pure';
  import Button from '../../dashboard/components/Button.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import {
    isConnectionLocked,
    isProviderBusy,
    isProviderLocked,
    providerActionKey,
    type ImportableModel
  } from '../logic/providers';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import ModelsPanel from './ModelsPanel.svelte';
  import ConnectionRow from './ConnectionRow.svelte';
  import ProviderIcon from './ProviderIcon.svelte';

  interface Props {
    card: ProviderCardItem;
    prefix: string;
    modelRows: ProviderModelRow[];
    ui: ActionState;
    testResults: ConnectionTestResults;
    ontoggleProvider: (card: ProviderCardItem, nextActive: boolean) => void;
    onback: () => void;
    onaddConnection: () => void;
    oneditConnection: (item: ProviderConnection) => void;
    ondeleteConnection: (id: string) => void;
    onreorderConnection: (id: string, direction: 'up' | 'down') => void;
    ontestConnection: (id: string) => void;
    ontestAllConnections: () => void;
    ontoggleConnection: (item: ProviderConnection, nextActive: boolean) => void;
    oneditNode: (node: ProviderNode) => void;
    ontestNode: (id: string) => void;
    ondeleteNode: (id: string) => void;
    onaddModel: (modelInput: string) => Promise<boolean>;
    ondeleteModel: (aliasKey: string) => void;
    modelMeta: ModelMetaMap;
    onfetchModels: (connectionId: string) => Promise<{ items: ImportableModel[]; total: number } | null>;
    onimportModels: (items: ImportableModel[]) => Promise<void>;
    ontestModel: (fullModel: string) => Promise<'ok' | 'error'>;
    onprobeModel: (fullModel: string) => Promise<boolean>;
    onrefreshModels: () => Promise<void>;
    onsavePrefix: (prefix: string) => Promise<string>;
  }

  let {
    card,
    prefix,
    modelRows,
    ui,
    testResults,
    ontoggleProvider,
    onback,
    onaddConnection,
    oneditConnection,
    ondeleteConnection,
    onreorderConnection,
    ontestConnection,
    ontestAllConnections,
    ontoggleConnection,
    oneditNode,
    ontestNode,
    ondeleteNode,
    onaddModel,
    ondeleteModel,
    modelMeta,
    onfetchModels,
    onimportModels,
    ontestModel,
    onprobeModel,
    onrefreshModels,
    onsavePrefix
  }: Props = $props();

  /** The prefix dialog. Null while it is closed. */
  let prefixDraft = $state<string | null>(null);
  let prefixError = $state('');
  let prefixSaving = $state(false);

  function editPrefix() {
    prefixError = '';
    prefixDraft = prefix;
  }

  async function submitPrefix(event: SubmitEvent) {
    event.preventDefault();
    prefixSaving = true;
    prefixError = await onsavePrefix((prefixDraft ?? '').trim());
    prefixSaving = false;
    if (!prefixError) prefixDraft = null;
  }

  // A provider action locks the node and model controls. A connection action also holds back provider-wide ones.
  let locked = $derived(isProviderLocked(ui, card.id));
  let providerBusy = $derived(isProviderBusy(ui, card.id, card.connections));
</script>

<div class="provider-detail">
  <div class="detail-topbar">
    <Button variant="secondary" size="sm" icon={ArrowLeft} onclick={onback}>
      Back to Providers
    </Button>
  </div>

  <div class="detail-hero">
    <div class="provider-card-identity">
      <ProviderIcon
        providerId={card.iconId}
        alt={card.name}
        shortCode={card.shortCode}
        color={card.color}
        size="lg"
        custom={card.kind === 'custom'}
      />
      <div class="detail-heading">
        <h2 class="detail-title" title={card.name}>{card.name}</h2>
        {#if card.node}
          <p class="rx-muted detail-subtitle">
            {card.subtitle} · {card.badgeLabel} ·
            <code class="rx-mono">{card.defaultBaseUrl}</code>
          </p>
        {/if}
      </div>
      <Button
        unstyled
        class="prefix-btn rx-mono"
        label={`Model prefix ${prefix}/, edit`}
        disabled={locked}
        onclick={editPrefix}
      >
        <span>{prefix}/</span>
        <Pencil size={12} aria-hidden="true" />
      </Button>
    </div>
    <div class="node-actions">
      {#if card.connections.length > 0}
        <span class="detail-toggle">
          <PillToggle
            checked={!card.stats.allDisabled}
            disabled={providerBusy}
            label={card.stats.allDisabled ? `Enable ${card.name}` : `Disable ${card.name}`}
            ontoggle={(next) => ontoggleProvider(card, next)}
          />
          <span aria-hidden="true">{card.stats.allDisabled ? 'Disabled' : 'Enabled'}</span>
        </span>
      {/if}
      <Button size="sm" icon={Plus} disabled={locked} onclick={onaddConnection}>
        Add Connection
      </Button>
      {#if card.node}
        {@const node = card.node}
        <Button
          variant="secondary"
          size="sm"
          icon={Activity}
          disabled={locked}
          onclick={() => ontestNode(node.id)}
        >
          Test node
        </Button>
        <Button
          variant="secondary"
          size="sm"
          icon={Pencil}
          disabled={locked}
          onclick={() => oneditNode(node)}
        >
          Edit
        </Button>
        <Button
          variant="danger"
          size="sm"
          icon={Trash2}
          disabled={locked}
          onclick={() => ondeleteNode(node.id)}
        >
          Delete
        </Button>
      {/if}
    </div>
  </div>

  <section class="provider-section" aria-labelledby="detail-connections-heading">
    <div class="section-header">
      <div class="card-header-title">
        <h2 id="detail-connections-heading">Connections</h2>
        <span class="rx-badge">{card.connections.length}</span>
        <span class="rx-field-hint">Listed in priority order.</span>
      </div>
      {#if card.connections.length > 0}
        <Button
          variant="secondary"
          size="sm"
          icon={RefreshCw}
          loading={isPending(ui, providerActionKey(card.id, 'test-all'))}
          disabled={providerBusy}
          onclick={ontestAllConnections}
        >
          Test One-by-One
        </Button>
      {/if}
    </div>

    <div class="rx-card conn-card">
      {#if card.connections.length === 0}
        <div class="empty-connections">
          <div class="empty-icon">
            <Server size={24} />
          </div>
          <p class="empty-title">No connections configured for {card.name}</p>
          <p class="rx-muted">Add an encrypted API key or endpoint connection to route requests through this provider.</p>
          <Button size="sm" icon={Plus} disabled={locked} onclick={onaddConnection}>
            Add Connection
          </Button>
        </div>
      {:else}
        <ol class="conn-list">
          {#each card.connections as conn, idx (conn.id)}
            <ConnectionRow
              connection={conn}
              order={idx + 1}
              testResult={testResults[conn.id]}
              locked={isConnectionLocked(ui, card.id, conn.id)}
              {providerBusy}
              isFirst={idx === 0}
              isLast={idx === card.connections.length - 1}
              ontest={ontestConnection}
              onedit={oneditConnection}
              ondelete={ondeleteConnection}
              ontoggle={ontoggleConnection}
              onmoveUp={(id) => onreorderConnection(id, 'up')}
              onmoveDown={(id) => onreorderConnection(id, 'down')}
            />
          {/each}
        </ol>
      {/if}
    </div>
  </section>

  {#key card.id}
    <ModelsPanel
      {card}
      {modelRows}
      {modelMeta}
      {ui}
      {onaddModel}
      {ondeleteModel}
      {onfetchModels}
      {onimportModels}
      {ontestModel}
      {onprobeModel}
      {onrefreshModels}
    />
  {/key}

  <ModalDialog
    open={prefixDraft !== null}
    title="Model prefix"
    onclose={() => (prefixDraft = null)}
    closeDisabled={prefixSaving}
  >
    <form class="rx-form-grid" onsubmit={submitPrefix}>
      <div class="rx-field span-all">
        <label for="provider-prefix">Prefix</label>
        <input id="provider-prefix" type="text" class="rx-mono" bind:value={prefixDraft} required />
        <span class="rx-field-hint">
          Shared by all connections of {card.name}. Saved models are renamed; combos and API key
          restrictions keep the old names.
        </span>
      </div>
      {#if prefixError}
        <div class="span-all"><StatusBanner errorMsg={prefixError} /></div>
      {/if}
      <div class="rx-actions rx-modal-actions span-all">
        <div class="rx-modal-actions-right">
          <Button variant="secondary" disabled={prefixSaving} onclick={() => (prefixDraft = null)}>
            Cancel
          </Button>
          <Button type="submit" loading={prefixSaving}>Save prefix</Button>
        </div>
      </div>
    </form>
  </ModalDialog>
</div>
