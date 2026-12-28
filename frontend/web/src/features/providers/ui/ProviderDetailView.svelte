<script lang="ts">
  import { Activity, ArrowLeft, KeyRound, Pencil, Plus, RefreshCw, Server, Trash2 } from '@lucide/svelte';
  import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
  import type { ProviderCardItem, ProviderModelRow } from '../logic/providers-pure';
  import BulkSelectBar from '../../dashboard/components/BulkSelectBar.svelte';
  import Button from '../../dashboard/components/Button.svelte';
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
      <div>
        <div class="detail-title-line">
          <h2>{card.name}</h2>
          <span class="rx-badge">{card.badgeLabel}</span>
          {#if card.stats.connectedCount > 0}
            <span class="rx-badge ok">{card.stats.connectedCount} Connected</span>
          {:else if card.stats.allDisabled}
            <span class="rx-badge off">Disabled</span>
          {/if}
        </div>
        <p class="rx-muted detail-subtitle">
          {card.connections.length} connection{card.connections.length === 1 ? '' : 's'}
        </p>
      </div>
    </div>
  </div>

  <!-- Card 1: Provider / Node Details -->
  <section class="rx-card detail-header-card" aria-labelledby="provider-details-heading">
    <div class="detail-header-row">
      <div>
        <h3 id="provider-details-heading" class="detail-card-title">{card.subtitle} Details</h3>
        <p class="rx-muted detail-subtitle">
          {card.badgeLabel} · <code class="rx-mono">{card.defaultBaseUrl}</code>
        </p>
      </div>

      <div class="node-actions">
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
        {/if}
      </div>
    </div>
  </section>

  <!-- Card 2: Connections -->
  <section class="rx-card" aria-labelledby="detail-connections-heading">
    <div class="card-header-bar">
      <div class="card-header-title">
        <KeyRound size={18} class="card-header-icon" />
        <h2 id="detail-connections-heading">Connections</h2>
        <span class="rx-badge">{card.connections.length}</span>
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

      <div class="conn-list">
        {#each card.connections as conn, idx (conn.id)}
          <ConnectionRow
            connection={conn}
            locked={isConnectionLocked(ui, card.id, conn.id)}
            {providerBusy}
            selected={activeSelectedIds.includes(conn.id)}
            isFirst={idx === 0}
            isLast={idx === card.connections.length - 1}
            showReorder={card.connections.length > 1}
            ontest={ontestConnection}
            onedit={oneditConnection}
            ondelete={ondeleteConnection}
            ontoggle={ontoggleConnection}
            ontoggleSelect={toggleSelectOne}
            onmoveUp={(id) => onreorderConnection(id, 'up')}
            onmoveDown={(id) => onreorderConnection(id, 'down')}
          />
        {/each}
      </div>
    {/if}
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
