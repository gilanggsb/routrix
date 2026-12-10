<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import { apiRequest, formatApiError, type ApiKeyMeta } from '../../../lib/api-client';
  import './keys.css';

  let apiKeys: ApiKeyMeta[] = $state([]);
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  let editingId: string | null = $state(null);
  let keyId = $state('');
  let keyName = $state('');
  let plaintextKey = $state('');
  let isActive = $state(true);
  let accessRestricted = $state(false);
  let accessAllow = $state('');

  async function loadKeys() {
    loading = true;
    const res = await apiRequest<{ apiKeys: ApiKeyMeta[] }>('/api/keys');
    loading = false;
    if (res.ok) apiKeys = res.data.apiKeys;
    else errorMsg = formatApiError(res);
  }

  onMount(() => {
    void loadKeys();
  });

  function resetForm() {
    editingId = null;
    keyId = '';
    keyName = '';
    plaintextKey = '';
    isActive = true;
    accessRestricted = false;
    accessAllow = '';
  }

  function startEdit(item: ApiKeyMeta) {
    editingId = item.id;
    keyId = item.id;
    keyName = item.name;
    plaintextKey = '';
    isActive = item.isActive;
    accessRestricted = item.accessRestricted;
    accessAllow = item.accessAllow ?? '';
  }

  async function submitKey(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    errorMsg = '';
    notice = '';

    const secret = plaintextKey.trim();
    plaintextKey = '';
    const trimmedAllow = accessAllow.trim();

    const res = editingId
      ? await apiRequest<{ apiKey: ApiKeyMeta }>(`/api/keys/${encodeURIComponent(editingId)}`, {
          method: 'PUT',
          body: {
            name: keyName.trim(),
            isActive,
            accessRestricted,
            accessAllow: trimmedAllow ? trimmedAllow : null
          }
        })
      : await apiRequest<{ apiKey: ApiKeyMeta }>('/api/keys', {
          method: 'POST',
          body: {
            id: keyId.trim(),
            name: keyName.trim(),
            plaintextKey: secret,
            isActive,
            accessRestricted,
            accessAllow: trimmedAllow ? trimmedAllow : null
          }
        });

    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingId
      ? `Updated API key metadata for "${res.data.apiKey.id}".`
      : `Stored encrypted API key "${res.data.apiKey.id}". Plaintext key is not retained or displayed.`;
    resetForm();
    await loadKeys();
  }

  async function removeKey(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await apiRequest(`/api/keys/${encodeURIComponent(id)}`, { method: 'DELETE' });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted API key "${id}".`;
    if (editingId === id) resetForm();
    await loadKeys();
  }
</script>

<svelte:head>
  <title>API Keys | Routrix</title>
</svelte:head>

<DashboardShell
  title="Client API Keys"
  subtitle="Metadata-only management for /v1/* client bearer keys. Raw keys are encrypted at rest and never echoed back."
>
  <div class="keys-page">
    {#if errorMsg}
      <div class="rx-banner error" role="alert">{errorMsg}</div>
    {/if}
    {#if notice}
      <div class="rx-banner success" role="status">{notice}</div>
    {/if}

    <section class="rx-card" aria-labelledby="key-form-heading">
      <h2 id="key-form-heading">{editingId ? `Edit API Key (${editingId})` : 'Create API Key'}</h2>
      <form class="rx-form-grid" onsubmit={submitKey}>
        <div class="rx-field">
          <label for="key-id">Key ID</label>
          <input id="key-id" type="text" bind:value={keyId} disabled={editingId !== null} required />
        </div>
        <div class="rx-field">
          <label for="key-name">Key Name</label>
          <input id="key-name" type="text" bind:value={keyName} required />
        </div>
        {#if editingId === null}
          <div class="rx-field span-all">
            <label for="key-secret">Plaintext API Key (submitted once, encrypted with AES-GCM)</label>
            <input id="key-secret" type="password" bind:value={plaintextKey} required />
          </div>
        {/if}
        <label class="rx-check">
          <input type="checkbox" bind:checked={isActive} />
          <span>Key active</span>
        </label>
        <label class="rx-check">
          <input type="checkbox" bind:checked={accessRestricted} />
          <span>Restrict allowed models</span>
        </label>
        <div class="rx-field span-all">
          <label for="key-allow">Allowed Model Patterns (comma-separated or JSON array, e.g. openai/*,fast)</label>
          <input id="key-allow" type="text" bind:value={accessAllow} placeholder="openai/*,claude/*" />
        </div>
        <div class="rx-actions span-all">
          <button class="rx-btn" type="submit" disabled={busy}>
            {editingId ? 'Save Key Metadata' : 'Create Key'}
          </button>
          {#if editingId}
            <button class="rx-btn secondary" type="button" onclick={resetForm}>Cancel</button>
          {/if}
        </div>
      </form>
    </section>

    <section class="rx-card" aria-labelledby="key-list-heading">
      <h2 id="key-list-heading">Stored Keys (Metadata Only)</h2>
      {#if loading}
        <p class="rx-muted">Loading API keys…</p>
      {:else if apiKeys.length === 0}
        <p class="rx-muted">No API keys configured.</p>
      {:else}
        <div class="rx-table-wrap">
          <table class="rx-table">
            <thead>
              <tr>
                <th>ID</th>
                <th>Name</th>
                <th>Secret</th>
                <th>Status</th>
                <th>Access Policy</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {#each apiKeys as item}
                <tr>
                  <td class="rx-mono">{item.id}</td>
                  <td>{item.name}</td>
                  <td><span class="rx-badge redacted">[REDACTED]</span></td>
                  <td>
                    <span class="rx-badge" class:ok={item.isActive} class:off={!item.isActive}>
                      {item.isActive ? 'active' : 'disabled'}
                    </span>
                  </td>
                  <td class="rx-mono">
                    {item.accessRestricted ? item.accessAllow || '(none allowed)' : 'unrestricted'}
                  </td>
                  <td>
                    <div class="key-actions">
                      <button class="rx-btn secondary small" type="button" onclick={() => startEdit(item)}>
                        Edit
                      </button>
                      <button class="rx-btn danger small" type="button" onclick={() => removeKey(item.id)}>
                        Delete
                      </button>
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>
  </div>
</DashboardShell>
