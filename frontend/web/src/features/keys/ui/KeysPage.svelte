<script lang="ts">
  import { onMount } from 'svelte';
  import { formatApiError, type ApiKeyMeta } from '../../../lib/api-client';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    deleteApiKey,
    listApiKeys,
    saveApiKey,
    type CreateApiKeyPayload
  } from '../services/keys-api';
  import ApiKeyForm from './ApiKeyForm.svelte';
  import ApiKeyTable from './ApiKeyTable.svelte';
  import './KeysPage.css';

  let apiKeys: ApiKeyMeta[] = $state([]);
  let editing: ApiKeyMeta | null = $state(null);
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  async function loadKeys() {
    loading = true;
    const res = await listApiKeys();
    loading = false;
    apiKeys = res.apiKeys;
    if (res.error) errorMsg = res.error;
  }

  onMount(() => {
    void loadKeys();
  });

  async function handleSave(payload: CreateApiKeyPayload) {
    busy = true;
    errorMsg = '';
    notice = '';
    const editingId = editing?.id ?? null;
    const res = await saveApiKey(editingId, payload);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingId
      ? `Updated API key metadata for "${res.data.apiKey.id}".`
      : `Stored encrypted API key "${res.data.apiKey.id}". Plaintext key is not retained or displayed.`;
    editing = null;
    await loadKeys();
  }

  async function handleDelete(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await deleteApiKey(id);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted API key "${id}".`;
    if (editing?.id === id) editing = null;
    await loadKeys();
  }
</script>

<div class="keys-page">
  <StatusBanner {errorMsg} {notice} />
  <ApiKeyForm
    {editing}
    {busy}
    onsubmitKey={handleSave}
    oncancel={() => (editing = null)}
  />
  <ApiKeyTable
    {apiKeys}
    {loading}
    onedit={(item) => (editing = item)}
    ondelete={(id) => void handleDelete(id)}
  />
</div>
