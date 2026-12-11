<script lang="ts">
  import { Activity, ArrowLeft, KeyRound, Pencil, Plus, RefreshCw, Server, Trash2 } from '@lucide/svelte';
  import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
  import type { ProviderCardItem, ProviderModelRow } from '../logic/providers-pure';
  import AvailableModelsCard from './AvailableModelsCard.svelte';
  import ConnectionRow from './ConnectionRow.svelte';

  interface Props {
    card: ProviderCardItem;
    prefix: string;
    modelRows: ProviderModelRow[];
    busy: boolean;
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
    busy,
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
    <button type="button" class="rx-btn secondary small" onclick={onback}>
      <ArrowLeft size={15} />
      <span>Back to Providers</span>
    </button>
  </div>

  <div class="detail-hero">
    <div class="provider-card-identity">
      <span class="provider-avatar lg" class:custom={card.kind === 'custom'}>
        {card.shortCode}
      </span>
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
        <button type="button" class="rx-btn small" disabled={busy} onclick={onaddConnection}>
          <Plus size={15} />
          <span>Add Connection</span>
        </button>
        {#if card.node}
          {@const node = card.node}
          <button
            type="button"
            class="rx-btn secondary small"
            disabled={busy}
            onclick={() => ontestNode(node.id)}
          >
            <Activity size={14} />
            <span>Test Node</span>
          </button>
          <button
            type="button"
            class="rx-btn secondary small"
            disabled={busy}
            onclick={() => oneditNode(node)}
          >
            <Pencil size={14} />
            <span>Edit</span>
          </button>
          <button
            type="button"
            class="rx-btn danger small"
            disabled={busy}
            onclick={() => ondeleteNode(node.id)}
          >
            <Trash2 size={14} />
            <span>Delete</span>
          </button>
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
        <button
          type="button"
          class="rx-btn secondary small"
          disabled={busy}
          onclick={ontestAllConnections}
        >
          <RefreshCw size={14} />
          <span>Test One-by-One</span>
        </button>
      {/if}
    </div>

    {#if card.connections.length === 0}
      <div class="empty-connections">
        <div class="empty-icon">
          <Server size={24} />
        </div>
        <p class="empty-title">No connections configured for {card.name}</p>
        <p class="rx-muted">Add an encrypted API key or endpoint connection to route requests through this provider.</p>
        <button type="button" class="rx-btn small" disabled={busy} onclick={onaddConnection}>
          <Plus size={15} />
          <span>Add Connection</span>
        </button>
      </div>
    {:else}
      <div class="conn-list-toolbar">
        <label class="select-all-check">
          <input
            type="checkbox"
            checked={allSelected}
            disabled={busy}
            onchange={(event) => toggleSelectAll(event.currentTarget.checked)}
          />
          <span>Select All</span>
        </label>

        {#if activeSelectedIds.length > 0}
          <button
            type="button"
            class="rx-btn danger small"
            disabled={busy}
            onclick={() => {
              const toDelete = [...activeSelectedIds];
              selectedIds = [];
              ondeleteSelectedConnections(toDelete);
            }}
          >
            <Trash2 size={14} />
            <span>
              {allSelected ? `Delete All (${activeSelectedIds.length})` : `Delete Selected (${activeSelectedIds.length})`}
            </span>
          </button>
        {/if}
      </div>

      <div class="conn-list">
        {#each card.connections as conn, idx (conn.id)}
          <ConnectionRow
            connection={conn}
            {busy}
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
    {busy}
    {onaddModel}
    {ondeleteModel}
    {onimportModels}
    {ontestModel}
  />
</div>
