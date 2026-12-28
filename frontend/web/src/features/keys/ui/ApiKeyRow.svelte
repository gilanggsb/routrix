<script lang="ts">
  import { Plus, SlidersHorizontal, Trash2, X } from '@lucide/svelte';
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import { isKeyLocked, keyActionKey } from '../logic/keys';
  import { formatKeyCreatedDate, parseAllowList } from '../logic/keys-pure';
  import { formatKeyLimitSummary } from '../logic/limits-pure';

  interface Props {
    apiKey: ApiKeyMeta;
    ui: ActionState;
    ontoggleActive: (key: ApiKeyMeta, nextActive: boolean) => void;
    ontoggleRestrict: (key: ApiKeyMeta, nextRestricted: boolean) => void;
    onopenAccessPicker: (key: ApiKeyMeta) => void;
    onopenLimits: (key: ApiKeyMeta) => void;
    onremoveAllowEntry: (key: ApiKeyMeta, entry: string) => void;
    ondelete: (id: string) => void;
  }

  let {
    apiKey,
    ui,
    ontoggleActive,
    ontoggleRestrict,
    onopenAccessPicker,
    onopenLimits,
    onremoveAllowEntry,
    ondelete
  }: Props = $props();

  let allowEntries = $derived(parseAllowList(apiKey.accessAllow));
  let limitSummary = $derived(formatKeyLimitSummary(apiKey));
  /** Any action on this key runs. Other keys stay usable. */
  let busy = $derived(isKeyLocked(ui, apiKey.id));
  let deleting = $derived(isPending(ui, keyActionKey(apiKey.id, 'delete')));
  let removingEntries = $derived(isPending(ui, keyActionKey(apiKey.id, 'allow')));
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

    <div class="key-limits-chips" data-key-limits-summary={apiKey.id}>
      {#if limitSummary.items.length === 0}
        <span class="key-limit-chip">{limitSummary.emptyLabel}</span>
      {:else}
        {#each limitSummary.items as item (item.key)}
          <span class="key-limit-chip is-limited" title={item.title}>{item.text}</span>
        {/each}
      {/if}
    </div>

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
              <Button
                class="key-allow-chip-remove"
                aria-label={`Remove ${entry}`}
                icon={X}
                loading={removingEntries}
                disabled={busy}
                onclick={() => onremoveAllowEntry(apiKey, entry)}
              />
            </span>
          {/each}
        {/if}

        <Button
          class="key-add-allow-btn"
          icon={Plus}
          disabled={busy}
          onclick={() => onopenAccessPicker(apiKey)}
        >
          Add combo or model
        </Button>
      </div>
    {/if}
  </div>

  <div class="key-row-actions">
    <Button
      variant="secondary"
      size="sm"
      icon={SlidersHorizontal}
      aria-label={`Limits for ${apiKey.name}`}
      disabled={busy}
      onclick={() => onopenLimits(apiKey)}
    >
      Limits
    </Button>
    <PillToggle
      checked={apiKey.isActive}
      disabled={busy}
      label={apiKey.isActive ? `Disable ${apiKey.name}` : `Enable ${apiKey.name}`}
      ontoggle={(next) => ontoggleActive(apiKey, next)}
    />
    <Button
      iconOnly
      class="danger"
      icon={Trash2}
      label={`Delete ${apiKey.name}`}
      loading={deleting}
      disabled={busy}
      onclick={() => ondelete(apiKey.id)}
    />
  </div>
</div>
