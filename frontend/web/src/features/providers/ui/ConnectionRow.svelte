<script lang="ts">
  import { Activity, ChevronDown, ChevronUp, Pencil, Trash2 } from '@lucide/svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';

  interface Props {
    connection: ProviderConnection;
    busy?: boolean;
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
    busy = false,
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
        disabled={busy}
        aria-label={`Select ${connection.name}`}
        onchange={(event) => ontoggleSelect(connection.id, event.currentTarget.checked)}
      />
    {/if}

    {#if showReorder}
      <div class="conn-reorder-btns">
        <button
          type="button"
          class="conn-reorder-btn"
          disabled={busy || isFirst}
          aria-label={`Move ${connection.name} up`}
          title="Move up"
          onclick={() => onmoveUp?.(connection.id)}
        >
          <ChevronUp size={14} />
        </button>
        <button
          type="button"
          class="conn-reorder-btn"
          disabled={busy || isLast}
          aria-label={`Move ${connection.name} down`}
          title="Move down"
          onclick={() => onmoveDown?.(connection.id)}
        >
          <ChevronDown size={14} />
        </button>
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
    <button
      class="rx-btn secondary small"
      type="button"
      disabled={busy}
      onclick={() => ontest(connection.id)}
    >
      <Activity size={14} />
      <span>Test</span>
    </button>
    <button
      class="rx-btn secondary small"
      type="button"
      disabled={busy}
      onclick={() => onedit(connection)}
    >
      <Pencil size={14} />
      <span>Edit</span>
    </button>
    <button
      class="rx-btn danger small"
      type="button"
      disabled={busy}
      onclick={() => ondelete(connection.id)}
    >
      <Trash2 size={14} />
      <span>Delete</span>
    </button>
    <PillToggle
      checked={connection.isActive}
      disabled={busy}
      label={connection.isActive ? `Disable ${connection.name}` : `Enable ${connection.name}`}
      ontoggle={(next) => ontoggle(connection, next)}
    />
  </div>
</div>
