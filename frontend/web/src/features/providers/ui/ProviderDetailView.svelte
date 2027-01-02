<script lang="ts">
  import { Activity, ChevronLeft, Pencil, Plus, RefreshCw, Server, Trash2 } from '@lucide/svelte';
  import type { ComboItem, ProviderConnection, ProviderNode } from '../../../lib/api-client';
  import {
    connectionStatus,
    displayBaseUrl,
    providerLastTest,
    type ConnectionTestResult,
    type ConnectionTestResults,
    type ModelMetaMap,
    type ProviderCardItem,
    type ProviderModelRow
  } from '../logic/providers-pure';
  import { APP_ROUTES } from '../../../lib/routes';
  import CopyButton from '../../dashboard/components/CopyButton.svelte';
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
  import ActionMenu from './ActionMenu.svelte';
  import ModelsPanel from './ModelsPanel.svelte';
  import ConnectionRow from './ConnectionRow.svelte';
  import ProviderIcon from './ProviderIcon.svelte';

  interface Props {
    card: ProviderCardItem;
    prefix: string;
    modelRows: ProviderModelRow[];
    ui: ActionState;
    testResults: ConnectionTestResults;
    /** The latest node or connection test of this provider. */
    lastTest?: ConnectionTestResult;
    ontoggleProvider: (card: ProviderCardItem, nextActive: boolean) => void;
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
    ondeleteModels: (aliases: string[], cleanupReferences: boolean) => Promise<boolean>;
    onloadModelReferences: () => Promise<{
      aliases: Record<string, string>;
      combos: ComboItem[];
      error: string;
    }>;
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
    lastTest,
    ontoggleProvider,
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
    ondeleteModels,
    onloadModelReferences,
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

  let baseUrl = $derived.by(() => {
    const stored = card.node ? undefined : card.connections[0]?.data.baseUrl;
    return typeof stored === 'string' && stored ? stored : card.defaultBaseUrl;
  });
  let healthyCount = $derived(
    card.connections.filter(
      (conn) => connectionStatus(conn.isActive, testResults[conn.id]).tone === 'ok'
    ).length
  );
  let lastStatus = $derived(providerLastTest(lastTest));
</script>

<div class="provider-detail">
  <nav class="detail-crumb" aria-label="Breadcrumb">
    <a href={APP_ROUTES.providers}>
      <ChevronLeft size={16} aria-hidden="true" />
      <span>Providers</span>
      <span aria-hidden="true">/</span>
      <strong>{card.name}</strong>
    </a>
  </nav>

  <div class="rx-card detail-card">
    <div class="detail-hero">
      <ProviderIcon
        providerId={card.iconId}
        alt={card.name}
        shortCode={card.shortCode}
        color={card.color}
        size="lg"
        custom={card.kind === 'custom'}
      />
      <div class="detail-heading">
        <div class="detail-title-row">
          <h2 class="detail-title" title={card.name}>{card.name}</h2>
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
        {#if card.node}
          <p class="rx-muted detail-subtitle">
            {card.subtitle.replace('Compatible', 'compatible')} · {card.badgeLabel}
          </p>
        {/if}
      </div>
      <div class="detail-actions">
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
        {/if}
        <Button size="sm" icon={Plus} disabled={locked} onclick={onaddConnection}>
          Add connection
        </Button>
        {#if card.node}
          {@const node = card.node}
          <ActionMenu label={`More actions for ${card.name}`}>
            {#snippet children(choose)}
              <Button
                unstyled
                role="menuitem"
                class="conn-menu-item"
                icon={Pencil}
                disabled={locked}
                onclick={() => choose(() => oneditNode(node))}
              >
                Edit node
              </Button>
              <hr />
              <Button
                unstyled
                role="menuitem"
                class="conn-menu-item danger"
                icon={Trash2}
                disabled={locked}
                onclick={() => choose(() => ondeleteNode(node.id))}
              >
                Delete node
              </Button>
            {/snippet}
          </ActionMenu>
        {/if}
      </div>
    </div>

    <dl class="detail-stats">
      <div>
        <dt>Base URL</dt>
        <dd>
          <code class="rx-mono detail-url" title={baseUrl}>{displayBaseUrl(baseUrl)}</code>
          <CopyButton value={baseUrl} ariaLabel="Copy base URL" size="sm" />
        </dd>
      </div>
      <div>
        <dt>Connections</dt>
        <dd>
          <span>{card.connections.length}</span>
          {#if healthyCount > 0}<span class="rx-badge ok">{healthyCount} healthy</span>{/if}
        </dd>
      </div>
      <div>
        <dt>Models</dt>
        <dd>{modelRows.length}</dd>
      </div>
      <div>
        <dt>Last test</dt>
        <dd class="detail-last-test {lastStatus.tone}" title={lastStatus.detail}>
          {lastStatus.text}
        </dd>
      </div>
    </dl>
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
      {ondeleteModels}
      {onloadModelReferences}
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
