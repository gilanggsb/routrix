<script lang="ts">
  import { onMount } from 'svelte';
  import { KeyRound, Plus } from '@lucide/svelte';
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import ModelPickerModal from '../../dashboard/components/ModelPickerModal.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    buildKeyAccessCatalog,
    createGeneratedKeyAction,
    deleteKeyAction,
    parseAllowList,
    serializeAllowList,
    toggleAllowEntry,
    updateKeyLimitsAction,
    updateKeyMetadataAction,
    type KeyAccessGroup
  } from '../logic/keys';
  import { fetchKeyAccessCatalog, listApiKeys, type ApiKeyLimitsPayload } from '../services/keys-api';
  import ApiEndpointCard from './ApiEndpointCard.svelte';
  import ApiKeyLimitsModal from './ApiKeyLimitsModal.svelte';
  import ApiKeyRow from './ApiKeyRow.svelte';
  import CreatedKeyModal from './CreatedKeyModal.svelte';
  import CreateKeyModal from './CreateKeyModal.svelte';
  import './KeysPage.css';

  let apiKeys: ApiKeyMeta[] = $state([]);
  let loading = $state(true);
  let ui = $state(createActionState());

  let showCreateModal = $state(false);
  let createdPlaintextKey: string | null = $state(null);

  let accessPickerKeyId: string | null = $state(null);
  let accessCatalogGroups: KeyAccessGroup[] = $state([]);
  let loadingCatalog = $state(false);
  let limitsModalKeyId: string | null = $state(null);

  let accessPickerKey = $derived(
    accessPickerKeyId ? (apiKeys.find((k) => k.id === accessPickerKeyId) ?? null) : null
  );
  let limitsModalKey = $derived(
    limitsModalKeyId ? (apiKeys.find((k) => k.id === limitsModalKeyId) ?? null) : null
  );

  async function loadKeys() {
    loading = true;
    const res = await listApiKeys();
    loading = false;
    apiKeys = res.apiKeys;
    if (res.error) ui.errorMsg = res.error;
  }

  onMount(() => {
    void loadKeys();
  });

  async function handleCreateKey(name: string): Promise<boolean> {
    return createGeneratedKeyAction(ui, name, async (plaintextKey) => {
      showCreateModal = false;
      createdPlaintextKey = plaintextKey;
      await loadKeys();
    });
  }

  async function handleDelete(id: string) {
    await deleteKeyAction(ui, id, async () => {
      if (accessPickerKeyId === id) accessPickerKeyId = null;
      if (limitsModalKeyId === id) limitsModalKeyId = null;
      await loadKeys();
    });
  }

  async function handleSaveLimits(
    key: ApiKeyMeta,
    payload: ApiKeyLimitsPayload
  ): Promise<string | null> {
    return updateKeyLimitsAction(ui, key, payload, async () => {
      limitsModalKeyId = null;
      await loadKeys();
    });
  }

  async function handleToggleActive(key: ApiKeyMeta, nextActive: boolean) {
    await updateKeyMetadataAction(ui, key, { isActive: nextActive }, loadKeys);
  }

  async function handleToggleRestrict(key: ApiKeyMeta, nextRestricted: boolean) {
    await updateKeyMetadataAction(ui, key, { accessRestricted: nextRestricted }, loadKeys);
  }

  async function openAccessPicker(key: ApiKeyMeta) {
    accessPickerKeyId = key.id;
    loadingCatalog = true;
    const catalog = await fetchKeyAccessCatalog();
    loadingCatalog = false;
    if (catalog.error) ui.errorMsg = catalog.error;
    accessCatalogGroups = buildKeyAccessCatalog(catalog);
  }

  async function handleToggleAllowEntry(entry: string) {
    if (!accessPickerKey) return;
    const current = parseAllowList(accessPickerKey.accessAllow);
    const next = toggleAllowEntry(current, entry);
    await updateKeyMetadataAction(
      ui,
      accessPickerKey,
      { accessRestricted: true, accessAllow: serializeAllowList(next) },
      loadKeys
    );
  }

  async function handleRemoveAllowEntry(key: ApiKeyMeta, entry: string) {
    const current = parseAllowList(key.accessAllow);
    const next = current.filter((item) => item.toLowerCase() !== entry.toLowerCase());
    await updateKeyMetadataAction(
      ui,
      key,
      { accessRestricted: true, accessAllow: serializeAllowList(next) },
      loadKeys
    );
  }

  async function handleSelectBatch(entries: string[]) {
    if (!accessPickerKey) return;
    const current = parseAllowList(accessPickerKey.accessAllow);
    const next = [...current];
    for (const entry of entries) {
      if (!next.some((item) => item.toLowerCase() === entry.toLowerCase())) {
        next.push(entry);
      }
    }
    await updateKeyMetadataAction(
      ui,
      accessPickerKey,
      { accessRestricted: true, accessAllow: serializeAllowList(next) },
      loadKeys
    );
  }

  async function handleDeselectBatch(entries: string[]) {
    if (!accessPickerKey) return;
    const removeSet = new Set(entries.map((e) => e.toLowerCase()));
    const current = parseAllowList(accessPickerKey.accessAllow);
    const next = current.filter((item) => !removeSet.has(item.toLowerCase()));
    await updateKeyMetadataAction(
      ui,
      accessPickerKey,
      { accessRestricted: true, accessAllow: serializeAllowList(next) },
      loadKeys
    );
  }
</script>

<div class="keys-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />

  <ApiEndpointCard />

  <section class="rx-card" aria-labelledby="api-keys-heading">
    <div class="keys-card-header">
      <div class="keys-card-title">
        <KeyRound size={18} class="keys-header-icon" />
        <h2 id="api-keys-heading">API Keys</h2>
      </div>
      <button
        type="button"
        class="rx-btn small"
        disabled={ui.busy}
        onclick={() => (showCreateModal = true)}
      >
        <Plus size={15} />
        <span>Create Key</span>
      </button>
    </div>

    <div class="require-key-row">
      <div>
        <strong>Require API key</strong>
        <p class="rx-muted">Requests without a valid key will be rejected</p>
      </div>
      <div class="require-key-status">
        <span class="rx-badge ok">Enforced</span>
        <PillToggle checked={true} disabled={true} label="Require API key (enforced)" ontoggle={() => {}} />
      </div>
    </div>

    {#if loading}
      <p class="rx-muted">Loading API keys…</p>
    {:else if apiKeys.length === 0}
      <div class="keys-empty-state">
        <div class="keys-empty-icon">
          <KeyRound size={26} />
        </div>
        <p class="keys-empty-title">No API keys yet</p>
        <p class="rx-muted">Create your first API key to get started</p>
        <button
          type="button"
          class="rx-btn small"
          disabled={ui.busy}
          onclick={() => (showCreateModal = true)}
        >
          <Plus size={15} />
          <span>Create Key</span>
        </button>
      </div>
    {:else}
      <div class="key-rows-list">
        {#each apiKeys as item (item.id)}
          <ApiKeyRow
            apiKey={item}
            busy={ui.busy}
            ontoggleActive={(k, next) => void handleToggleActive(k, next)}
            ontoggleRestrict={(k, next) => void handleToggleRestrict(k, next)}
            onopenAccessPicker={(k) => void openAccessPicker(k)}
            onopenLimits={(k) => (limitsModalKeyId = k.id)}
            onremoveAllowEntry={(k, entry) => void handleRemoveAllowEntry(k, entry)}
            ondelete={(id) => void handleDelete(id)}
          />
        {/each}
      </div>
    {/if}
  </section>

  <CreateKeyModal
    open={showCreateModal}
    busy={ui.busy}
    oncreate={handleCreateKey}
    onclose={() => (showCreateModal = false)}
  />

  <CreatedKeyModal
    plaintextKey={createdPlaintextKey}
    onclose={() => (createdPlaintextKey = null)}
  />

  <ModelPickerModal
    open={accessPickerKey !== null}
    title={accessPickerKey ? `Allowed for "${accessPickerKey.name}"` : 'Allowed models'}
    groups={accessCatalogGroups}
    selectedEntries={accessPickerKey ? parseAllowList(accessPickerKey.accessAllow) : []}
    {loadingCatalog}
    busy={ui.busy}
    customPatternPlaceholder="Add wildcard or custom pattern (e.g. openai/*)"
    ontoggleEntry={(entry) => void handleToggleAllowEntry(entry)}
    onselectBatch={(entries) => void handleSelectBatch(entries)}
    ondeselectBatch={(entries) => void handleDeselectBatch(entries)}
    onclose={() => (accessPickerKeyId = null)}
  />

  <ApiKeyLimitsModal
    apiKey={limitsModalKey}
    busy={ui.busy}
    onsave={handleSaveLimits}
    onclose={() => (limitsModalKeyId = null)}
  />
</div>
