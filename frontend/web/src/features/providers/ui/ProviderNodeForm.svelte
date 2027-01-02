<script lang="ts">
  import type { ProviderNode } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import type { ReauthStep } from '../logic/providers';
  import {
    buildNodePayload,
    isValidProviderPrefix,
    nodeDraftFromModel,
    suggestUniqueAutoPrefix
  } from '../logic/providers-pure';
  import type { ProviderNodePayload } from '../services/providers-api';
  import ReauthPasswordField from './ReauthPasswordField.svelte';

  interface Props {
    editing: ProviderNode | null;
    defaultType?: 'openai-compatible' | 'anthropic-compatible';
    takenPrefixes?: ReadonlyArray<string>;
    /** The save request runs. Locks the form and the dialog close. */
    saving: boolean;
    errorMsg: string;
    onsubmitNode: (
      payload: ProviderNodePayload,
      reauthPassword: string
    ) => Promise<ReauthStep | null>;
    oncancel: () => void;
  }

  const NODE_TYPES = ['openai-compatible', 'anthropic-compatible'];

  let {
    editing,
    defaultType = 'openai-compatible',
    takenPrefixes = [],
    saving,
    errorMsg,
    onsubmitNode,
    oncancel
  }: Props = $props();

  let draft = $state(nodeDraftFromModel(null, 'openai-compatible'));
  let reauth = $state<ReauthStep | null>(null);
  let reauthPassword = $state('');

  $effect(() => {
    draft = nodeDraftFromModel(editing, defaultType);
    reauth = null;
    reauthPassword = '';
  });

  let typeOptions = $derived(
    NODE_TYPES.includes(draft.type) || !draft.type ? NODE_TYPES : [draft.type, ...NODE_TYPES]
  );
  let autoPrefix = $derived(suggestUniqueAutoPrefix(draft.name, takenPrefixes, 'node'));
  let editingLegacyWithoutPrefix = $derived(
    editing !== null &&
      !(typeof editing.data.prefix === 'string' && editing.data.prefix.trim().length > 0)
  );
  let prefixError = $derived(
    draft.prefix.trim() && !isValidProviderPrefix(draft.prefix)
      ? 'Use letters, digits, dot, dash or underscore, starting with a letter or digit.'
      : ''
  );

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (prefixError) return;
    const password = reauthPassword;
    reauthPassword = '';
    reauth = await onsubmitNode(buildNodePayload(draft), password);
  }
</script>

<form class="drawer-form" onsubmit={handleSubmit}>
  <div class="form-group" role="group" aria-labelledby="node-basics-title">
    <p id="node-basics-title" class="form-group-title">Basics</p>
    <div class="rx-field">
      <label for="node-name">Node Name</label>
      <input id="node-name" type="text" bind:value={draft.name} placeholder="Weize Router" required />
    </div>
    <div class="rx-field">
      <label for="node-type">Node Type</label>
      <select id="node-type" bind:value={draft.type}>
        {#each typeOptions as option}
          <option value={option}>{option}</option>
        {/each}
      </select>
    </div>
    <div class="rx-field">
      <label for="node-prefix">Prefix (optional)</label>
      <input
        id="node-prefix"
        type="text"
        class="rx-mono"
        bind:value={draft.prefix}
        placeholder={draft.name.trim() ? autoPrefix : 'weize'}
        aria-invalid={prefixError ? 'true' : 'false'}
        aria-describedby="node-prefix-hint"
      />
      {#if prefixError}
        <span id="node-prefix-hint" class="rx-field-hint is-error">{prefixError}</span>
      {:else if !draft.prefix.trim()}
        <span id="node-prefix-hint" class="rx-field-hint">
          {#if editingLegacyWithoutPrefix}
            Leave blank to auto-assign <code class="rx-mono">{autoPrefix}/</code> (saved models will be renamed).
          {:else}
            Leave blank to auto-assign <code class="rx-mono">{autoPrefix}/</code>.
          {/if}
        </span>
      {:else}
        <span id="node-prefix-hint" class="rx-field-hint">
          Models will route as <code class="rx-mono">{draft.prefix.trim()}/&lt;model&gt;</code>.
        </span>
      {/if}
    </div>
  </div>
  <div class="form-group" role="group" aria-labelledby="node-endpoint-title">
    <p id="node-endpoint-title" class="form-group-title">Endpoint</p>
    <div class="rx-field">
      <label for="node-base-url">Node Base URL</label>
      <input id="node-base-url" type="text" bind:value={draft.baseUrl} required />
    </div>
    <div class="rx-field">
      <label for="node-proxy-url">Proxy URL (optional)</label>
      <input id="node-proxy-url" type="text" bind:value={draft.proxyUrl} placeholder="https://proxy..." />
    </div>
  </div>

  {#if reauth}
    <ReauthPasswordField
      bind:value={reauthPassword}
      reason={reauth.reason}
      error={reauth.error}
      disabled={saving}
    />
  {/if}
  {#if errorMsg}
    <StatusBanner {errorMsg} />
  {/if}

  <div class="rx-drawer-footer">
    <Button variant="secondary" disabled={saving} onclick={oncancel}>Cancel</Button>
    <Button type="submit" loading={saving} disabled={Boolean(prefixError)}>
      {editing ? 'Save Node' : 'Create Node'}
    </Button>
  </div>
</form>
