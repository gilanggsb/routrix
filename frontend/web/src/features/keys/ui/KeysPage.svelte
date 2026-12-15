<script lang="ts">
  import { onMount } from 'svelte';
  import { KeyRound, Plus } from '@lucide/svelte';
  import ModelPickerModal from '../../dashboard/components/ModelPickerModal.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { parseAllowList } from '../logic/keys';
  import { KeysState } from '../state/keys-state.svelte';
  import ApiEndpointCard from './ApiEndpointCard.svelte';
  import ApiKeyLimitsModal from './ApiKeyLimitsModal.svelte';
  import ApiKeyRow from './ApiKeyRow.svelte';
  import CreatedKeyModal from './CreatedKeyModal.svelte';
  import CreateKeyModal from './CreateKeyModal.svelte';
  import './KeysPage.css';

  const state = new KeysState();

  onMount(() => {
    void state.loadKeys();
  });
</script>

<div class="keys-page">
  <StatusBanner errorMsg={state.ui.errorMsg} notice={state.ui.notice} />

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
        disabled={state.ui.busy}
        onclick={() => (state.showCreateModal = true)}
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

    {#if state.loading}
      <p class="rx-muted">Loading API keys…</p>
    {:else if state.apiKeys.length === 0}
      <div class="keys-empty-state">
        <div class="keys-empty-icon">
          <KeyRound size={26} />
        </div>
        <p class="keys-empty-title">No API keys yet</p>
        <p class="rx-muted">Create your first API key to get started</p>
        <button
          type="button"
          class="rx-btn small"
          disabled={state.ui.busy}
          onclick={() => (state.showCreateModal = true)}
        >
          <Plus size={15} />
          <span>Create Key</span>
        </button>
      </div>
    {:else}
      <div class="key-rows-list">
        {#each state.apiKeys as item (item.id)}
          <ApiKeyRow
            apiKey={item}
            busy={state.ui.busy}
            ontoggleActive={(k, next) => void state.toggleActive(k, next)}
            ontoggleRestrict={(k, next) => void state.toggleRestrict(k, next)}
            onopenAccessPicker={(k) => void state.openAccessPicker(k)}
            onopenLimits={(k) => (state.limitsModalKeyId = k.id)}
            onremoveAllowEntry={(k, entry) => void state.removeAllowEntry(k, entry)}
            ondelete={(id) => void state.deleteKey(id)}
          />
        {/each}
      </div>
    {/if}
  </section>

  <CreateKeyModal
    open={state.showCreateModal}
    busy={state.ui.busy}
    oncreate={state.createKey}
    onclose={() => (state.showCreateModal = false)}
  />

  <CreatedKeyModal
    plaintextKey={state.createdPlaintextKey}
    onclose={() => (state.createdPlaintextKey = null)}
  />

  <ModelPickerModal
    open={state.accessPickerKey !== null}
    title={state.accessPickerKey ? `Allowed for "${state.accessPickerKey.name}"` : 'Allowed models'}
    groups={state.accessCatalogGroups}
    selectedEntries={state.accessPickerKey ? parseAllowList(state.accessPickerKey.accessAllow) : []}
    loadingCatalog={state.loadingCatalog}
    busy={state.ui.busy}
    customPatternPlaceholder="Add wildcard or custom pattern (e.g. openai/*)"
    ontoggleEntry={(entry) => void state.toggleAllowEntry(entry)}
    onselectBatch={(entries) => void state.selectBatch(entries)}
    ondeselectBatch={(entries) => void state.deselectBatch(entries)}
    onclose={() => (state.accessPickerKeyId = null)}
  />

  <ApiKeyLimitsModal
    apiKey={state.limitsModalKey}
    busy={state.ui.busy}
    onsave={state.saveLimits}
    onclose={() => (state.limitsModalKeyId = null)}
  />
</div>
