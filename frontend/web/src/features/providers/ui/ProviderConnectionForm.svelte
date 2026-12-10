<script lang="ts">
  import type { ProviderConnection } from '../../../lib/api-client';
  import type { ProviderConnectionPayload } from '../services/providers-api';

  interface Props {
    editing: ProviderConnection | null;
    busy: boolean;
    onsubmitConnection: (payload: ProviderConnectionPayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitConnection, oncancel }: Props = $props();

  let connId = $state('');
  let connProvider = $state('openai');
  let connAuthType = $state('apikey');
  let connName = $state('');
  let connBaseUrl = $state('https://api.openai.com/v1');
  let connProxyUrl = $state('');
  let connApiKey = $state('');
  let connPriority = $state(1);
  let connActive = $state(true);

  $effect(() => {
    if (editing) {
      connId = editing.id;
      connProvider = editing.provider;
      connAuthType = editing.authType;
      connName = editing.name;
      connBaseUrl = typeof editing.data.baseUrl === 'string' ? editing.data.baseUrl : '';
      connProxyUrl = typeof editing.data.proxyUrl === 'string' ? editing.data.proxyUrl : '';
      connApiKey = '';
      connPriority = editing.priority;
      connActive = editing.isActive;
    } else {
      connId = '';
      connProvider = 'openai';
      connAuthType = 'apikey';
      connName = '';
      connBaseUrl = 'https://api.openai.com/v1';
      connProxyUrl = '';
      connApiKey = '';
      connPriority = 1;
      connActive = true;
    }
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const data: Record<string, unknown> = { baseUrl: connBaseUrl.trim() };
    if (connProxyUrl.trim()) data.proxyUrl = connProxyUrl.trim();
    const secret = connApiKey.trim();
    connApiKey = '';
    if (secret) data.apiKey = secret;

    await onsubmitConnection({
      id: connId.trim(),
      provider: connProvider.trim(),
      authType: connAuthType.trim(),
      name: connName.trim(),
      priority: Number(connPriority) || 1,
      isActive: connActive,
      data
    });
  }
</script>

<section class="rx-card" aria-labelledby="conn-form-heading">
  <h2 id="conn-form-heading">
    {editing ? `Edit Connection (${editing.id})` : 'Add Provider Connection'}
  </h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="conn-id">Connection ID</label>
      <input id="conn-id" type="text" bind:value={connId} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="conn-provider">Provider</label>
      <select id="conn-provider" bind:value={connProvider}>
        <option value="openai">openai</option>
        <option value="claude">claude</option>
        <option value="openai-responses">openai-responses</option>
        <option value="openai-compatible">openai-compatible</option>
      </select>
    </div>
    <div class="rx-field">
      <label for="conn-name">Display Name</label>
      <input id="conn-name" type="text" bind:value={connName} required />
    </div>
    <div class="rx-field">
      <label for="conn-priority">Priority</label>
      <input id="conn-priority" type="number" bind:value={connPriority} />
    </div>
    <div class="rx-field span-all">
      <label for="conn-base-url">Upstream Base URL</label>
      <input id="conn-base-url" type="text" bind:value={connBaseUrl} required />
    </div>
    <div class="rx-field">
      <label for="conn-proxy-url">Optional Proxy URL</label>
      <input id="conn-proxy-url" type="text" bind:value={connProxyUrl} />
    </div>
    <div class="rx-field">
      <label for="conn-api-key">Provider API Key (stored encrypted, never echoed)</label>
      <input
        id="conn-api-key"
        type="password"
        bind:value={connApiKey}
        placeholder={editing ? 'Re-enter key to retain/update secret' : 'sk-...'}
        required={editing === null}
      />
    </div>
    <label class="rx-check span-all">
      <input type="checkbox" bind:checked={connActive} />
      <span>Connection active</span>
    </label>
    <div class="rx-actions span-all">
      <button class="rx-btn" type="submit" disabled={busy}>
        {editing ? 'Save Connection' : 'Create Connection'}
      </button>
      {#if editing}
        <button class="rx-btn secondary" type="button" onclick={oncancel}>Cancel</button>
      {/if}
    </div>
  </form>
</section>
