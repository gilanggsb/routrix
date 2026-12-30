<script lang="ts">
  import type { ProviderNode } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import type { ReauthStep } from '../logic/providers';
  import { buildNodePayload, nodeDraftFromModel } from '../logic/providers-pure';
  import type { ProviderNodePayload } from '../services/providers-api';
  import ReauthPasswordField from './ReauthPasswordField.svelte';

  interface Props {
    editing: ProviderNode | null;
    defaultType?: 'openai-compatible' | 'anthropic-compatible';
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

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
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
      <input id="node-prefix" type="text" bind:value={draft.prefix} placeholder="weize" />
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
    <Button type="submit" loading={saving}>
      {editing ? 'Save Node' : 'Create Node'}
    </Button>
  </div>
</form>
