<script lang="ts">
  import { Plus, Trash2, X } from '@lucide/svelte';
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import { formatKeyCreatedDate, parseAllowList } from '../logic/keys-pure';

  interface Props {
    apiKey: ApiKeyMeta;
    busy?: boolean;
    ontoggleActive: (key: ApiKeyMeta, nextActive: boolean) => void;
    ontoggleRestrict: (key: ApiKeyMeta, nextRestricted: boolean) => void;
    onopenAccessPicker: (key: ApiKeyMeta) => void;
    onremoveAllowEntry: (key: ApiKeyMeta, entry: string) => void;
    ondelete: (id: string) => void;
  }

  let {
    apiKey,
    busy = false,
    ontoggleActive,
    ontoggleRestrict,
    onopenAccessPicker,
    onremoveAllowEntry,
    ondelete
  }: Props = $props();

  let allowEntries = $derived(parseAllowList(apiKey.accessAllow));
</script>

<div class="key-row" class:is-paused={!apiKey.isActive} data-key-row={apiKey.name}>
  <div class="key-row-main">
    <div class="key-row-head">
      <strong>{apiKey.name}</strong>
      {#if !apiKey.isActive}
        <span class="rx-badge off">Paused</span>
      {/if}
    </div>

    <code class="rx-mono key-masked-secret">sk-••••••••••••••••••••[REDACTED]</code>

    <p class="key-created-date">Created {formatKeyCreatedDate(apiKey.createdAt)}</p>

    <div class="key-restrict-row">
      <PillToggle
        checked={apiKey.accessRestricted}
        disabled={busy}
        label={`Restrict access for ${apiKey.name}`}
        ontoggle={(next) => ontoggleRestrict(apiKey, next)}
      />
      <span class="key-restrict-label">Restrict access</span>
    </div>

    {#if apiKey.accessRestricted}
      <div class="key-allow-list">
        {#if allowEntries.length === 0}
          <span class="key-allow-warning">
            No combos or models allowed — this key can call nothing.
          </span>
        {:else}
          {#each allowEntries as entry (entry)}
            <span class="key-allow-chip">
              <code>{entry}</code>
              <button
                type="button"
                class="key-allow-chip-remove"
                aria-label={`Remove ${entry}`}
                disabled={busy}
                onclick={() => onremoveAllowEntry(apiKey, entry)}
              >
                <X size={12} />
              </button>
            </span>
          {/each}
        {/if}

        <button
          type="button"
          class="key-add-allow-btn"
          disabled={busy}
          onclick={() => onopenAccessPicker(apiKey)}
        >
          <Plus size={13} />
          <span>Add combo or model</span>
        </button>
      </div>
    {/if}
  </div>

  <div class="key-row-actions">
    <PillToggle
      checked={apiKey.isActive}
      disabled={busy}
      label={apiKey.isActive ? `Disable ${apiKey.name}` : `Enable ${apiKey.name}`}
      ontoggle={(next) => ontoggleActive(apiKey, next)}
    />
    <button
      type="button"
      class="rx-icon-btn danger"
      aria-label={`Delete ${apiKey.name}`}
      title={`Delete ${apiKey.name}`}
      disabled={busy}
      onclick={() => ondelete(apiKey.id)}
    >
      <Trash2 size={16} />
    </button>
  </div>
</div>
