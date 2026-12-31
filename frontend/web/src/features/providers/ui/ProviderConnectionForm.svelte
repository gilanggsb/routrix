<script lang="ts">
  import { Activity, ChevronDown } from '@lucide/svelte';
  import { tick, untrack } from 'svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import { createActionState, isPending } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { testConnectionDraftAction, type ReauthStep } from '../logic/providers';
  import {
    BUILTIN_PROVIDER_DEFS,
    buildConnectionPayload,
    connectionDraftFromModel,
    hasExplicitPrefix,
    headerRowError,
    isValidProviderPrefix,
    resolveBaseUrlForProviderChange,
    suggestUniqueAutoPrefix,
    type ProviderCardItem
  } from '../logic/providers-pure';
  import type { EnvVar } from '../services/env-api';
  import type { ProviderConnectionPayload } from '../services/providers-api';
  import HeadersEditor from './HeadersEditor.svelte';
  import ProviderIcon from './ProviderIcon.svelte';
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
    oncreateVariable: () => void;
    /** Add flow: returns to the provider step. */
    onback: () => void;
    /** Add flow: the picked provider with its icon. */
    pickedCard?: ProviderCardItem | null;
    onsubmitConnection: (
      payload: ProviderConnectionPayload,
      reauthPassword: string
    ) => Promise<ReauthStep | null>;
    oncancel: () => void;
    prefixFor: (providerId: string) => string;
    takenPrefixesFor?: (providerId: string) => ReadonlyArray<string>;
    cardFor?: (providerId: string) => ProviderCardItem | null;
    /** Leaves the form for the page where the prefix is edited. */
    onchangePrefix: (providerId: string) => void;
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
    oncreateVariable,
    onback,
    pickedCard = null,
    onsubmitConnection,
    oncancel,
    prefixFor,
    takenPrefixesFor,
    cardFor,
    onchangePrefix
  }: Props = $props();

  let draft = $state(connectionDraftFromModel(null));
  let previousProvider = $state('openai');
  let testUi = $state(createActionState());
  let testing = $derived(isPending(testUi, 'test:draft'));
  let reauth = $state<ReauthStep | null>(null);
  let reauthPassword = $state('');
  function suggestedPrefixFor(providerId: string): string {
    const card = cardFor?.(providerId) ?? (pickedCard?.id === providerId ? pickedCard : null);
    if (card && hasExplicitPrefix(card)) return card.prefix.trim();
    if (card?.kind === 'custom') {
      const taken = takenPrefixesFor ? takenPrefixesFor(providerId) : [];
      return suggestUniqueAutoPrefix(card.name, taken, 'node');
    }
    return prefixFor(providerId);
  }

  let headersInvalid = $derived(draft.headers.some((_, i) => headerRowError(draft.headers, i)));
  let currentCard = $derived(cardFor?.(draft.provider) ?? pickedCard ?? null);
  let isFirstConnection = $derived(!editing && (currentCard?.connections.length ?? 0) === 0);
  let suggestedPrefix = $derived(suggestedPrefixFor(draft.provider));
  let prefixError = $derived(
    isFirstConnection && draft.prefix.trim() && !isValidProviderPrefix(draft.prefix)
      ? 'Use letters, digits, dot, dash or underscore, starting with a letter or digit.'
      : ''
  );
  let advancedOpen = $state(false);

  // A folded section must not hide why the form cannot be saved.
  $effect(() => {
    if (headersInvalid) advancedOpen = true;
  });

  /** The add draft exists. Another pick then keeps the typed input. */
  let started = false;

  $effect(() => {
    const target = editing;
    const provider = defaultProvider;
    const baseUrl = defaultBaseUrl;
    untrack(() => {
      if (!target && started && provider) {
        if (provider === draft.provider) return;
        draft.baseUrl = resolveBaseUrlForProviderChange(
          draft.provider,
          provider,
          draft.baseUrl,
          optionBaseUrls
        );
        draft.provider = provider;
        draft.prefix = suggestedPrefixFor(provider);
      } else {
        draft = connectionDraftFromModel(target, { provider, baseUrl });
        if (!target) {
          draft.prefix = suggestedPrefixFor(draft.provider);
        }
        started = !target;
      }
      previousProvider = draft.provider;
      testUi = createActionState();
      reauth = null;
      reauthPassword = '';
    });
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

  /** Picking a provider removes the focused tile, so the add form takes the focus. */
  function focusOnAdd(node: HTMLInputElement) {
    // After the tick the dialog has noted which element opened it.
    if (!editing) void tick().then(() => node.focus());
  }

  let selectOptions = $derived(
    !draft.provider || providerOptions.some((opt) => opt.id === draft.provider)
      ? providerOptions
      : [{ id: draft.provider, label: draft.provider }, ...providerOptions]
  );

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (headersInvalid || prefixError) return;
    const payload = buildConnectionPayload(draft, draft.apiKey, {
      includePrefix: isFirstConnection
    });
    const password = reauthPassword;
    reauthPassword = '';
    reauth = await onsubmitConnection(payload, password);
    // A retry must send the same key, so it stays until the save succeeds.
    if (!reauth && !errorMsg) draft.apiKey = '';
  }

  async function handleTestConnection() {
    const password = reauthPassword;
    const step = await testConnectionDraftAction(testUi, editing, draft, draft.apiKey, password);
    if (step) {
      reauth = step;
      reauthPassword = '';
    } else if (reauth) {
      // The password passed; Save needs it too, so the field and its value stay.
      reauth = { ...reauth, error: '' };
    }
  }
</script>

{#snippet prefixField()}
  {#if isFirstConnection}
    <div class="rx-field">
      <label for="conn-prefix">Model prefix (optional)</label>
      <input
        id="conn-prefix"
        type="text"
        class="rx-mono"
        bind:value={draft.prefix}
        placeholder={suggestedPrefix}
        aria-invalid={prefixError ? 'true' : 'false'}
        aria-describedby="conn-prefix-hint"
      />
      {#if prefixError}
        <span id="conn-prefix-hint" class="rx-field-hint is-error">{prefixError}</span>
      {:else if !draft.prefix.trim()}
        <span id="conn-prefix-hint" class="rx-field-hint">
          Leave blank to use <code class="rx-mono">{suggestedPrefix}/</code>. Shared by all connections of this provider.
        </span>
      {:else}
        <span id="conn-prefix-hint" class="rx-field-hint">
          Models will route as <code class="rx-mono">{draft.prefix.trim()}/&lt;model&gt;</code>. Shared by all connections of this provider.
        </span>
      {/if}
    </div>
  {:else}
    <div class="rx-field">
      <label for="conn-prefix">Model prefix</label>
      <input id="conn-prefix" type="text" class="rx-mono" value={`${prefixFor(draft.provider)}/`} readonly />
      <span class="rx-field-hint">
        Shared by all connections of this provider.
        <Button unstyled class="link-btn" disabled={saving} onclick={() => onchangePrefix(draft.provider)}>
          Change on the provider page
        </Button>
      </span>
    </div>
  {/if}
{/snippet}

{#snippet baseUrlField()}
  <div class="rx-field">
    <label for="conn-base-url">Base URL</label>
    <input id="conn-base-url" type="text" bind:value={draft.baseUrl} required />
  </div>
{/snippet}

{#snippet apiKeyField()}
  <div class="rx-field">
    <label for="conn-api-key">API key</label>
    <input
      id="conn-api-key"
      type="password"
      autocomplete="new-password"
      bind:value={draft.apiKey}
      placeholder={editing ? 'Leave blank to keep existing key' : 'sk-...'}
      required={editing === null}
    />
    <span class="rx-field-hint">Stored encrypted, never echoed.</span>
  </div>
{/snippet}

{#snippet proxyField()}
  <div class="rx-field">
    <label for="conn-proxy-url">Proxy URL (optional)</label>
    <input id="conn-proxy-url" type="text" bind:value={draft.proxyUrl} placeholder="https://proxy..." />
  </div>
{/snippet}

{#snippet headersEditor()}
  <HeadersEditor
    bind:rows={draft.headers}
    {envVars}
    {envLoading}
    {envLoadError}
    disabled={saving}
    {oncreateVariable}
  />
{/snippet}

<form class="drawer-form" onsubmit={handleSubmit}>
  {#if !editing}
    <div class="picked-provider">
      {#if pickedCard}
        <ProviderIcon
          providerId={pickedCard.iconId}
          alt=""
          shortCode={pickedCard.shortCode}
          color={pickedCard.color}
          custom={pickedCard.kind === 'custom'}
        />
      {/if}
      <strong>{pickedCard?.name ?? draft.provider}</strong>
      <Button variant="ghost" size="sm" disabled={saving} onclick={onback}>Change</Button>
    </div>
  {/if}

  {#if !editing}
    {@render prefixField()}
  {/if}

  <div class="name-order-row">
    <div class="rx-field">
      <label for="conn-name">Name</label>
      <input id="conn-name" {@attach focusOnAdd} type="text" bind:value={draft.name} placeholder="e.g. Production" required />
    </div>
    <div class="rx-field">
      <label for="conn-priority">Order</label>
      <input id="conn-priority" type="number" bind:value={draft.priority} />
    </div>
  </div>

  {#if editing}
    <div class="rx-field">
      <label for="conn-provider">Provider</label>
      <select id="conn-provider" value={draft.provider} onchange={handleProviderChange}>
        {#each selectOptions as option}
          <option value={option.id}>{option.label}</option>
        {/each}
      </select>
    </div>
    {@render prefixField()}
    {@render baseUrlField()}
    {@render apiKeyField()}
    {@render proxyField()}
    {@render headersEditor()}
  {:else}
    {@render apiKeyField()}
    <details class="advanced-section" bind:open={advancedOpen} oninvalidcapture={() => (advancedOpen = true)}>
      <summary>
        <span>Advanced</span>
        <span class="rx-field-hint">Base URL, proxy, headers</span>
        <ChevronDown size={16} class="advanced-chevron" aria-hidden="true" />
      </summary>
      <div class="advanced-body">
        {@render baseUrlField()}
        {@render proxyField()}
        {@render headersEditor()}
      </div>
    </details>
  {/if}

  <div class="test-box">
    <div>
      <strong>Check before saving</strong>
      <span class="rx-field-hint">Sends one request with these settings.</span>
    </div>
    <Button
      variant="secondary"
      size="sm"
      icon={Activity}
      loading={testing}
      loadingLabel="Testing…"
      disabled={saving || headersInvalid}
      onclick={() => void handleTestConnection()}
    >
      Run test
    </Button>
  </div>

  {#if testUi.errorMsg || testUi.notice}
    <StatusBanner errorMsg={testUi.errorMsg} notice={testUi.notice} />
  {/if}

  {#if reauth}
    <ReauthPasswordField
      bind:value={reauthPassword}
      reason={reauth.reason}
      error={reauth.error}
      disabled={saving || testing}
    />
  {/if}

  {#if errorMsg}
    <StatusBanner {errorMsg} />
  {/if}

  <div class="rx-drawer-footer">
    {#if editing}
      <Button variant="secondary" disabled={saving} onclick={oncancel}>Cancel</Button>
    {:else}
      <Button variant="secondary" disabled={saving} onclick={onback}>Back</Button>
    {/if}
    <Button type="submit" loading={saving} disabled={testing || headersInvalid || Boolean(prefixError)}>
      {editing ? 'Save' : 'Add connection'}
    </Button>
  </div>
</form>
