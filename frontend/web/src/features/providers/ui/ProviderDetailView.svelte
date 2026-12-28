<script lang="ts">
  import { Activity, ArrowLeft, Pencil, Plus, RefreshCw, Server, Trash2 } from '@lucide/svelte';
  import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
  import type {
    ConnectionTestResults,
    ProviderCardItem,
    ProviderModelRow
  } from '../logic/providers-pure';
  import BulkSelectBar from '../../dashboard/components/BulkSelectBar.svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import {
    isConnectionLocked,
    isProviderBusy,
    isProviderLocked,
    providerActionKey
  } from '../logic/providers';
  import AvailableModelsCard from './AvailableModelsCard.svelte';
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
    ondeleteSelectedConnections: (ids: string[]) => void;
    onreorderConnection: (id: string, direction: 'up' | 'down') => void;
    ontestConnection: (id: string) => void;
    ontestAllConnections: () => void;
    ontoggleConnection: (item: ProviderConnection, nextActive: boolean) => void;
    oneditNode: (node: ProviderNode) => void;
    ontestNode: (id: string) => void;
    ondeleteNode: (id: string) => void;
    onaddModel: (modelInput: string) => Promise<boolean>;
    ondeleteModel: (aliasKey: string) => void;
    onimportModels: (connectionId: string) => void;
    ontestModel: (fullModel: string) => Promise<'ok' | 'error'>;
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
    ondeleteSelectedConnections,
    onreorderConnection,
    ontestConnection,
    ontestAllConnections,
    ontoggleConnection,
    oneditNode,
    ontestNode,
    ondeleteNode,
    onaddModel,
    ondeleteModel,
    onimportModels,
    ontestModel
  }: Props = $props();

  let selectedIds: string[] = $state([]);

  // A provider action locks the node and model controls. A connection action also holds back provider-wide ones.
  let locked = $derived(isProviderLocked(ui, card.id));
  let providerBusy = $derived(isProviderBusy(ui, card.id, card.connections));

  let activeSelectedIds = $derived(
    selectedIds.filter((id) => card.connections.some((conn) => conn.id === id))
  );
  let allSelected = $derived(
    card.connections.length > 0 && activeSelectedIds.length === card.connections.length
  );

  function toggleSelectAll(checked: boolean) {
    selectedIds = checked ? card.connections.map((conn) => conn.id) : [];
  }

  function toggleSelectOne(id: string, checked: boolean) {
    if (checked) {
      if (!activeSelectedIds.includes(id)) selectedIds = [...activeSelectedIds, id];
    } else {
      selectedIds = activeSelectedIds.filter((item) => item !== id);
    }
  }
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
      <h2 class="detail-title" title={card.name}>{card.name}</h2>
    </div>
    <div class="node-actions">
      {#if card.connections.length > 0}
        <PillToggle
          checked={!card.stats.allDisabled}
          disabled={providerBusy}
          label={card.stats.allDisabled ? `Enable ${card.name}` : `Disable ${card.name}`}
          ontoggle={(next) => ontoggleProvider(card, next)}
        />
      {/if}
      <Button size="sm" icon={Plus} disabled={locked} onclick={onaddConnection}>
        Add Connection
      </Button>
    </div>
  </div>

  {#if card.node}
    {@const node = card.node}
    <section class="rx-card detail-header-card" aria-labelledby="provider-details-heading">
      <div class="detail-header-row">
        <div class="detail-node-info">
          <h3 id="provider-details-heading" class="detail-card-title">{card.subtitle} Details</h3>
          <p class="rx-muted detail-subtitle">
            {card.badgeLabel} · <code class="rx-mono">{card.defaultBaseUrl}</code>
          </p>
        </div>

        <div class="node-actions">
          <Button
            variant="secondary"
            size="sm"
            icon={Activity}
            disabled={locked}
            onclick={() => ontestNode(node.id)}
          >
            Test Node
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
        </div>
      </div>
    </section>
  {/if}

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
        <BulkSelectBar
          selectedCount={activeSelectedIds.length}
          {allSelected}
          label="Select All"
          busy={providerBusy}
          deleting={isPending(ui, providerActionKey(card.id, 'bulk-delete'))}
          ontoggleAll={toggleSelectAll}
          ondeleteSelected={() => {
            const toDelete = [...activeSelectedIds];
            selectedIds = [];
            ondeleteSelectedConnections(toDelete);
          }}
        />

        <ol class="conn-list">
          {#each card.connections as conn, idx (conn.id)}
            <ConnectionRow
              connection={conn}
              order={idx + 1}
              testResult={testResults[conn.id]}
              locked={isConnectionLocked(ui, card.id, conn.id)}
              {providerBusy}
              selected={activeSelectedIds.includes(conn.id)}
              isFirst={idx === 0}
              isLast={idx === card.connections.length - 1}
              ontest={ontestConnection}
              onedit={oneditConnection}
              ondelete={ondeleteConnection}
              ontoggle={ontoggleConnection}
              ontoggleSelect={toggleSelectOne}
              onmoveUp={(id) => onreorderConnection(id, 'up')}
              onmoveDown={(id) => onreorderConnection(id, 'down')}
            />
          {/each}
        </ol>
      {/if}
    </div>
  </section>

  <!-- Card 3: Available Models -->
  <AvailableModelsCard
    {card}
    {prefix}
    {modelRows}
    connections={card.connections}
    {ui}
    {onaddModel}
    {ondeleteModel}
    {onimportModels}
    {ontestModel}
  />
</div>
