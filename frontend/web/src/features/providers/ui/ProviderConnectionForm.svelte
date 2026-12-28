<script lang="ts">
  import { Activity } from '@lucide/svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import { createActionState, isPending } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { testConnectionDraftAction, type ReauthStep } from '../logic/providers';
  import {
    BUILTIN_PROVIDER_DEFS,
    buildConnectionPayload,
    connectionDraftFromModel,
    headerRowError,
    resolveBaseUrlForProviderChange
  } from '../logic/providers-pure';
  import type { EnvVar } from '../services/env-api';
  import type { ProviderConnectionPayload } from '../services/providers-api';
  import HeadersEditor from './HeadersEditor.svelte';
  import ReauthPasswordField from './ReauthPasswordField.svelte';

  interface ProviderOption {
    id: string;
    label: string;
    defaultBaseUrl?: string;
  }

  interface Props {
    editing: ProviderConnection | null;
    defaultProvider?: string;
    defaultBaseUrl?: string;
    providerOptions?: ReadonlyArray<ProviderOption>;
    /** The save request runs. Locks the form and the dialog close. */
    saving: boolean;
    errorMsg: string;
    envVars: EnvVar[];
    envLoading: boolean;
    envLoadError: string;
    onsubmitConnection: (
      payload: ProviderConnectionPayload,
      reauthPassword: string
    ) => Promise<ReauthStep | null>;
    oncancel: () => void;
  }

  let {
    editing,
    defaultProvider,
    defaultBaseUrl,
    providerOptions = BUILTIN_PROVIDER_DEFS.map((d) => ({
      id: d.id,
      label: d.name,
      defaultBaseUrl: d.defaultBaseUrl
    })),
    saving,
    errorMsg,
    envVars,
    envLoading,
    envLoadError,
    onsubmitConnection,
    oncancel
  }: Props = $props();

  let draft = $state(connectionDraftFromModel(null));
  let previousProvider = $state('openai');
  let testUi = $state(createActionState());
  let testing = $derived(isPending(testUi, 'test:draft'));
  let reauth = $state<ReauthStep | null>(null);
  let reauthPassword = $state('');
  let headersInvalid = $derived(draft.headers.some((_, i) => headerRowError(draft.headers, i)));

  $effect(() => {
    draft = connectionDraftFromModel(editing, {
      provider: defaultProvider,
      baseUrl: defaultBaseUrl
    });
    previousProvider = draft.provider;
    testUi = createActionState();
    reauth = null;
    reauthPassword = '';
  });

  let optionBaseUrls = $derived(
    new Map(
      providerOptions
        .filter((opt) => opt.defaultBaseUrl)
        .map((opt) => [opt.id, opt.defaultBaseUrl as string])
    )
  );

  function handleProviderChange(event: Event) {
    const nextProvider = (event.currentTarget as HTMLSelectElement).value;
    if (!editing) {
      draft.baseUrl = resolveBaseUrlForProviderChange(
        previousProvider,
        nextProvider,
        draft.baseUrl,
        optionBaseUrls
      );
    }
    draft.provider = nextProvider;
    previousProvider = nextProvider;
  }

  let selectOptions = $derived(
    !draft.provider || providerOptions.some((opt) => opt.id === draft.provider)
      ? providerOptions
      : [{ id: draft.provider, label: draft.provider }, ...providerOptions]
  );

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (headersInvalid) return;
    const payload = buildConnectionPayload(draft, draft.apiKey);
    const password = reauthPassword;
    reauthPassword = '';
    reauth = await onsubmitConnection(payload, password);
    // A retry must send the same key, so it stays until the save succeeds.
    if (!reauth && !errorMsg) draft.apiKey = '';
  }

  async function handleTestConnection() {
    const password = reauthPassword;
    reauthPassword = '';
    reauth = await testConnectionDraftAction(testUi, editing, draft, draft.apiKey, password);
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
    <select id="conn-provider" value={draft.provider} onchange={handleProviderChange}>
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

  <div class="span-all">
    <HeadersEditor
      bind:rows={draft.headers}
      {envVars}
      {envLoading}
      {envLoadError}
      disabled={saving}
      onleave={oncancel}
    />
  </div>

  {#if reauth}
    <div class="span-all">
      <ReauthPasswordField
        bind:value={reauthPassword}
        reason={reauth.reason}
        error={reauth.error}
        disabled={saving || testing}
      />
    </div>
  {/if}

  {#if errorMsg}
    <div class="span-all">
      <StatusBanner {errorMsg} />
    </div>
  {/if}

  {#if testUi.errorMsg || testUi.notice}
    <div class="span-all">
      <StatusBanner errorMsg={testUi.errorMsg} notice={testUi.notice} />
    </div>
  {/if}

  <div class="rx-actions rx-modal-actions span-all">
    <Button
      variant="secondary"
      icon={Activity}
      loading={testing}
      loadingLabel="Testing…"
      disabled={saving || headersInvalid}
      onclick={() => void handleTestConnection()}
    >
      Test Connection
    </Button>
    <div class="rx-modal-actions-right">
      <Button variant="secondary" disabled={saving} onclick={oncancel}>Cancel</Button>
      <Button type="submit" loading={saving} disabled={testing || headersInvalid}>
        {editing ? 'Save Connection' : 'Create Connection'}
      </Button>
    </div>
  </div>
</form>
