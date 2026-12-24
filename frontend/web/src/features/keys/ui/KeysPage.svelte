<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { page } from '$app/state';
  import { KeyRound, Plus } from '@lucide/svelte';
  import ModelPickerModal from '../../dashboard/components/ModelPickerModal.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { parseAllowList } from '../logic/keys';
  import { KeysState } from '../state/keys-state.svelte';
  import ApiEndpointCard from './ApiEndpointCard.svelte';
  import ApiKeyLimitsModal from './ApiKeyLimitsModal.svelte';
  import ApiKeyRow from './ApiKeyRow.svelte';
  import CreatedKeyModal from './CreatedKeyModal.svelte';
  import CreateKeyModal from './CreateKeyModal.svelte';
  import './KeysPage.css';

  const keysState = new KeysState();
  let highlightedTarget = $state(false);
  let navigationKey = $derived(`${page.url.pathname}?${page.url.searchParams.toString()}`);
  let focusedNavigationKey = $state('');
  let toastError = $derived(keysState.ui.errorMsg);

  function dismissError() {
    if (keysState.ui.errorMsg === toastError) {
      keysState.ui.errorMsg = '';
    }
  }

  $effect(() => {
    if (page.url.searchParams.get('target') !== 'list') return;
    const key = navigationKey;
    if (focusedNavigationKey === key) return;
    let cancelled = false;
    const focus = () => {
      const target = document.getElementById('api-keys-target');
      if (!target || cancelled) return false;
      target.scrollIntoView({ block: 'start', behavior: window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
      const heading = target.querySelector<HTMLElement>('h2') ?? target;
      if (!heading.hasAttribute('tabindex')) heading.setAttribute('tabindex', '-1');
      heading.focus({ preventScroll: true });
      highlightedTarget = true;
      focusedNavigationKey = key;
      window.setTimeout(() => { if (focusedNavigationKey === key) highlightedTarget = false; }, 900);
      return true;
    };
    const observer = new MutationObserver(() => {
      if (focus()) observer.disconnect();
    });
    observer.observe(document.body, { childList: true, subtree: true });
    void tick().then(() => { if (focus()) observer.disconnect(); });
    return () => { cancelled = true; observer.disconnect(); };
  });

  onMount(() => {
    void keysState.loadKeys();
  });
</script>

<div class="keys-page">
  <StatusBanner notice={keysState.ui.notice} />
  <ErrorToast message={toastError} ondismiss={dismissError} />

  <ApiEndpointCard />

  <section id="api-keys-target" class:keys-target-highlight={highlightedTarget} class="rx-card" aria-labelledby="api-keys-heading">
    <div class="keys-card-header">
      <div class="keys-card-title">
        <KeyRound size={18} class="keys-header-icon" />
        <h2 id="api-keys-heading">API Keys</h2>
      </div>
      <button
        type="button"
        class="rx-btn small"
        disabled={keysState.ui.busy}
        onclick={() => (keysState.showCreateModal = true)}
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

    {#if keysState.loading}
      <p class="rx-muted">Loading API keys…</p>
    {:else if keysState.apiKeys.length === 0}
      <div class="keys-empty-state">
        <div class="keys-empty-icon">
          <KeyRound size={26} />
        </div>
        <p class="keys-empty-title">No API keys yet</p>
        <p class="rx-muted">Create your first API key to get started</p>
        <button
          type="button"
          class="rx-btn small"
          disabled={keysState.ui.busy}
          onclick={() => (keysState.showCreateModal = true)}
        >
          <Plus size={15} />
          <span>Create Key</span>
        </button>
      </div>
    {:else}
      <div class="key-rows-list">
        {#each keysState.apiKeys as item (item.id)}
          <ApiKeyRow
            apiKey={item}
            busy={keysState.ui.busy}
            ontoggleActive={(k, next) => void keysState.toggleActive(k, next)}
            ontoggleRestrict={(k, next) => void keysState.toggleRestrict(k, next)}
            onopenAccessPicker={(k) => void keysState.openAccessPicker(k)}
            onopenLimits={(k) => void keysState.openLimits(k)}
            onremoveAllowEntry={(k, entry) => void keysState.removeAllowEntry(k, entry)}
            ondelete={(id) => void keysState.deleteKey(id)}
          />
        {/each}
      </div>
    {/if}
  </section>

  <CreateKeyModal
    open={keysState.showCreateModal}
    busy={keysState.ui.busy}
    oncreate={keysState.createKey}
    onclose={() => (keysState.showCreateModal = false)}
  />

  <CreatedKeyModal
    plaintextKey={keysState.createdPlaintextKey}
    onclose={() => (keysState.createdPlaintextKey = null)}
  />

  <ModelPickerModal
    open={keysState.accessPickerKey !== null}
    title={keysState.accessPickerKey ? `Allowed for "${keysState.accessPickerKey.name}"` : 'Allowed models'}
    groups={keysState.accessCatalogGroups}
    selectedEntries={keysState.accessPickerKey ? parseAllowList(keysState.accessPickerKey.accessAllow) : []}
    loadingCatalog={keysState.loadingCatalog}
    busy={keysState.ui.busy}
    customPatternPlaceholder="Add wildcard or custom pattern (e.g. openai/*)"
    ontoggleEntry={(entry) => void keysState.toggleAllowEntry(entry)}
    onselectBatch={(entries) => void keysState.selectBatch(entries)}
    ondeselectBatch={(entries) => void keysState.deselectBatch(entries)}
    onclose={() => (keysState.accessPickerKeyId = null)}
  />

  <ApiKeyLimitsModal
    apiKey={keysState.limitsModalKey}
    globalPrivacy={keysState.globalPrivacy}
    busy={keysState.ui.busy}
    onsave={keysState.saveLimits}
    onclose={() => (keysState.limitsModalKeyId = null)}
  />
</div>
