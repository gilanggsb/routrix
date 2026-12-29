<script lang="ts">
  import { Activity, ChevronDown, ChevronUp, Pencil, Trash2 } from '@lucide/svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import {
    connectionMeta,
    connectionStatus,
    type ConnectionTestResult
  } from '../logic/providers-pure';
  import ActionMenu from './ActionMenu.svelte';

  interface Props {
    connection: ProviderConnection;
    /** Position in the list, from 1. */
    order: number;
    testResult?: ConnectionTestResult;
    /** This connection or its provider is busy. Locks the row actions. */
    locked?: boolean;
    /** A provider-wide action runs (reorder, toggle all). Locks reorder. */
    providerBusy?: boolean;
    isFirst?: boolean;
    isLast?: boolean;
    ontest: (id: string) => void;
    onedit: (item: ProviderConnection) => void;
    ondelete: (id: string) => void;
    ontoggle: (item: ProviderConnection, nextActive: boolean) => void;
    onmoveUp?: (id: string) => void;
    onmoveDown?: (id: string) => void;
  }

  let {
    connection,
    order,
    testResult,
    locked = false,
    providerBusy = false,
    isFirst = true,
    isLast = true,
    ontest,
    onedit,
    ondelete,
    ontoggle,
    onmoveUp,
    onmoveDown
  }: Props = $props();

  let status = $derived(connectionStatus(connection.isActive, testResult));
  let meta = $derived(connectionMeta(connection.data));
</script>

<li class="conn-row" class:is-paused={!connection.isActive} data-connection-id={connection.id}>
  <div class="conn-row-select">
    <span class="conn-order">{order}</span>
  </div>

  <div class="conn-row-info">
    <strong title={connection.name}>{connection.name}</strong>
    <code class="rx-mono conn-url">
      {typeof connection.data.baseUrl === 'string' ? connection.data.baseUrl : '-'}
    </code>
  </div>

  <div class="conn-row-meta">
    {#if meta.length}<span>{meta.join(' · ')}</span>{/if}
  </div>

  <span class="conn-status {status.tone}" title={status.detail}>{status.text}</span>

  <div class="conn-row-actions">
    <PillToggle
      checked={connection.isActive}
      disabled={locked}
      label={connection.isActive ? `Disable ${connection.name}` : `Enable ${connection.name}`}
      ontoggle={(next) => ontoggle(connection, next)}
    />
    <Button variant="ghost" size="sm" icon={Activity} disabled={locked} onclick={() => ontest(connection.id)}>
      Test
    </Button>
    <ActionMenu label={`More actions for ${connection.name}`}>
      {#snippet children(choose)}
        <Button
          unstyled
          role="menuitem"
          class="conn-menu-item"
          icon={Pencil}
          disabled={locked}
          onclick={() => choose(() => onedit(connection))}
        >
          Edit
        </Button>
        <Button
          unstyled
          role="menuitem"
          class="conn-menu-item"
          icon={ChevronUp}
          disabled={providerBusy || locked || isFirst}
          onclick={() => choose(() => onmoveUp?.(connection.id))}
        >
          Move up
        </Button>
        <Button
          unstyled
          role="menuitem"
          class="conn-menu-item"
          icon={ChevronDown}
          disabled={providerBusy || locked || isLast}
          onclick={() => choose(() => onmoveDown?.(connection.id))}
        >
          Move down
        </Button>
        <Button
          unstyled
          role="menuitem"
          class="conn-menu-item danger"
          icon={Trash2}
          disabled={locked}
          onclick={() => choose(() => ondelete(connection.id))}
        >
          Delete
        </Button>
      {/snippet}
    </ActionMenu>
  </div>
</li>
