<script lang="ts">
  import { Activity, ChevronDown, ChevronUp, Pencil, Trash2 } from '@lucide/svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';

  interface Props {
    connection: ProviderConnection;
    /** This connection or its provider is busy. Locks the row actions. */
    locked?: boolean;
    /** A provider-wide action runs (reorder, bulk delete, toggle all). Locks selection and reorder. */
    providerBusy?: boolean;
    selected?: boolean;
    isFirst?: boolean;
    isLast?: boolean;
    showReorder?: boolean;
    ontest: (id: string) => void;
    onedit: (item: ProviderConnection) => void;
    ondelete: (id: string) => void;
    ontoggle: (item: ProviderConnection, nextActive: boolean) => void;
    ontoggleSelect?: (id: string, nextSelected: boolean) => void;
    onmoveUp?: (id: string) => void;
    onmoveDown?: (id: string) => void;
  }

  let {
    connection,
    locked = false,
    providerBusy = false,
    selected = false,
    isFirst = true,
    isLast = true,
    showReorder = false,
    ontest,
    onedit,
    ondelete,
    ontoggle,
    ontoggleSelect,
    onmoveUp,
    onmoveDown
  }: Props = $props();
</script>

<div class="conn-row" class:is-paused={!connection.isActive} data-connection-id={connection.id}>
  <div class="conn-row-left">
    {#if ontoggleSelect}
      <input
        type="checkbox"
        checked={selected}
        disabled={providerBusy}
        aria-label={`Select ${connection.name}`}
        onchange={(event) => ontoggleSelect(connection.id, event.currentTarget.checked)}
      />
    {/if}

    {#if showReorder}
      <div class="conn-reorder-btns">
        <Button
          iconOnly
          size="sm"
          class="conn-reorder-btn"
          icon={ChevronUp}
          disabled={providerBusy || locked || isFirst}
          label={`Move ${connection.name} up`}
          onclick={() => onmoveUp?.(connection.id)}
        />
        <Button
          iconOnly
          size="sm"
          class="conn-reorder-btn"
          icon={ChevronDown}
          disabled={providerBusy || locked || isLast}
          label={`Move ${connection.name} down`}
          onclick={() => onmoveDown?.(connection.id)}
        />
      </div>
    {/if}

    <div class="conn-row-info">
      <div class="conn-row-title">
        <strong>{connection.name}</strong>
        <span class="rx-badge">#{connection.priority}</span>
        <span class="rx-badge" class:ok={connection.isActive} class:off={!connection.isActive}>
          {connection.isActive ? 'active' : 'disabled'}
        </span>
      </div>

      <div class="conn-row-sub">
        <code class="rx-mono conn-url">
          {typeof connection.data.baseUrl === 'string' ? connection.data.baseUrl : '-'}
        </code>
        {#if connection.data.apiKey}
          <span class="rx-badge redacted">apiKey: {connection.data.apiKey}</span>
        {/if}
        {#if connection.data.accessToken}
          <span class="rx-badge redacted">token: {connection.data.accessToken}</span>
        {/if}
      </div>
    </div>
  </div>

  <div class="conn-row-actions">
    <Button variant="secondary" size="sm" icon={Activity} disabled={locked} onclick={() => ontest(connection.id)}>
      Test
    </Button>
    <Button variant="secondary" size="sm" icon={Pencil} disabled={locked} onclick={() => onedit(connection)}>
      Edit
    </Button>
    <Button variant="danger" size="sm" icon={Trash2} disabled={locked} onclick={() => ondelete(connection.id)}>
      Delete
    </Button>
    <PillToggle
      checked={connection.isActive}
      disabled={locked}
      label={connection.isActive ? `Disable ${connection.name}` : `Enable ${connection.name}`}
      ontoggle={(next) => ontoggle(connection, next)}
    />
  </div>
</div>
