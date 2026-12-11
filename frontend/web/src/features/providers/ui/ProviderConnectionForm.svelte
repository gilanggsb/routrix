<script lang="ts">
  import { Activity } from '@lucide/svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { testConnectionDraftAction } from '../logic/providers';
  import {
    BUILTIN_PROVIDER_DEFS,
    buildConnectionPayload,
    connectionDraftFromModel
  } from '../logic/providers-pure';
  import type { ProviderConnectionPayload } from '../services/providers-api';

  interface ProviderOption {
    id: string;
    label: string;
  }

  interface Props {
    editing: ProviderConnection | null;
    defaultProvider?: string;
    defaultBaseUrl?: string;
    providerOptions?: ReadonlyArray<ProviderOption>;
    busy: boolean;
    onsubmitConnection: (payload: ProviderConnectionPayload) => Promise<void>;
    oncancel: () => void;
  }

  let {
    editing,
    defaultProvider,
    defaultBaseUrl,
    providerOptions = BUILTIN_PROVIDER_DEFS.map((d) => ({ id: d.id, label: d.name })),
    busy,
    onsubmitConnection,
    oncancel
  }: Props = $props();

  let draft = $state(connectionDraftFromModel(null));
  let testUi = $state(createActionState());

  $effect(() => {
    draft = connectionDraftFromModel(editing, {
      provider: defaultProvider,
      baseUrl: defaultBaseUrl
    });
    testUi = createActionState();
  });

  let selectOptions = $derived(
    !draft.provider || providerOptions.some((opt) => opt.id === draft.provider)
      ? providerOptions
      : [{ id: draft.provider, label: draft.provider }, ...providerOptions]
  );

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const secret = draft.apiKey;
    draft.apiKey = '';
    await onsubmitConnection(buildConnectionPayload(draft, secret));
  }

  async function handleTestConnection() {
    await testConnectionDraftAction(testUi, editing, draft, draft.apiKey);
  }
</script>

<form class="rx-form-grid" onsubmit={handleSubmit}>
  <div class="rx-field">
    <label for="conn-name">Display Name</label>
    <input id="conn-name" type="text" bind:value={draft.name} placeholder="Primary Key" required />
  </div>
  <div class="rx-field">
    <label for="conn-priority">Priority</label>
    <input id="conn-priority" type="number" bind:value={draft.priority} />
  </div>
  <div class="rx-field span-all">
    <label for="conn-provider">Provider</label>
    <select id="conn-provider" bind:value={draft.provider}>
      {#each selectOptions as option}
        <option value={option.id}>{option.label}</option>
      {/each}
    </select>
  </div>
  <div class="rx-field span-all">
    <label for="conn-base-url">Upstream Base URL</label>
    <input id="conn-base-url" type="text" bind:value={draft.baseUrl} required />
  </div>
  <div class="rx-field">
    <label for="conn-proxy-url">Optional Proxy URL</label>
    <input id="conn-proxy-url" type="text" bind:value={draft.proxyUrl} placeholder="https://proxy..." />
  </div>
  <div class="rx-field">
    <label for="conn-api-key">Provider API Key</label>
    <input
      id="conn-api-key"
      type="password"
      bind:value={draft.apiKey}
      placeholder={editing ? 'Leave blank to keep existing key' : 'sk-...'}
      required={editing === null}
    />
    <span class="rx-field-hint">Stored encrypted, never echoed.</span>
  </div>

  {#if testUi.errorMsg || testUi.notice}
    <div class="span-all">
      <StatusBanner errorMsg={testUi.errorMsg} notice={testUi.notice} />
    </div>
  {/if}

  <div class="rx-actions rx-modal-actions span-all">
    <button
      class="rx-btn secondary"
      type="button"
      disabled={busy || testUi.busy}
      onclick={() => void handleTestConnection()}
    >
      <Activity size={15} />
      <span>{testUi.busy ? 'Testing…' : 'Test Connection'}</span>
    </button>
    <div class="rx-modal-actions-right">
      <button class="rx-btn secondary" type="button" onclick={oncancel}>Cancel</button>
      <button class="rx-btn" type="submit" disabled={busy || testUi.busy}>
        {editing ? 'Save Connection' : 'Create Connection'}
      </button>
    </div>
  </div>
</form>
