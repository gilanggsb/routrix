<script lang="ts">
  import type { ProviderConnection } from '../../../lib/api-client';
  import { buildConnectionPayload, connectionDraftFromModel } from '../logic/providers-pure';
  import type { ProviderConnectionPayload } from '../services/providers-api';

  interface Props {
    editing: ProviderConnection | null;
    busy: boolean;
    onsubmitConnection: (payload: ProviderConnectionPayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitConnection, oncancel }: Props = $props();
  let draft = $state(connectionDraftFromModel(null));

  $effect(() => {
    draft = connectionDraftFromModel(editing);
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const secret = draft.apiKey;
    draft.apiKey = '';
    await onsubmitConnection(buildConnectionPayload(draft, secret));
  }
</script>

<section class="rx-card" aria-labelledby="conn-form-heading">
  <h2 id="conn-form-heading">
    {editing ? `Edit Connection (${editing.id})` : 'Add Provider Connection'}
  </h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="conn-id">Connection ID</label>
      <input id="conn-id" type="text" bind:value={draft.id} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="conn-provider">Provider</label>
      <select id="conn-provider" bind:value={draft.provider}>
        <option value="openai">openai</option>
        <option value="claude">claude</option>
        <option value="openai-responses">openai-responses</option>
        <option value="openai-compatible">openai-compatible</option>
      </select>
    </div>
    <div class="rx-field">
      <label for="conn-name">Display Name</label>
      <input id="conn-name" type="text" bind:value={draft.name} required />
    </div>
    <div class="rx-field">
      <label for="conn-priority">Priority</label>
      <input id="conn-priority" type="number" bind:value={draft.priority} />
    </div>
    <div class="rx-field span-all">
      <label for="conn-base-url">Upstream Base URL</label>
      <input id="conn-base-url" type="text" bind:value={draft.baseUrl} required />
    </div>
    <div class="rx-field">
      <label for="conn-proxy-url">Optional Proxy URL</label>
      <input id="conn-proxy-url" type="text" bind:value={draft.proxyUrl} />
    </div>
    <div class="rx-field">
      <label for="conn-api-key">Provider API Key (stored encrypted, never echoed)</label>
      <input
        id="conn-api-key"
        type="password"
        bind:value={draft.apiKey}
        placeholder={editing ? 'Re-enter key to retain/update secret' : 'sk-...'}
        required={editing === null}
      />
    </div>
    <label class="rx-check span-all">
      <input type="checkbox" bind:checked={draft.isActive} />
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
