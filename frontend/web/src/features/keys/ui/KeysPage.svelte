<script lang="ts">
  import { onMount } from 'svelte';
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { deleteKeyAction, saveKeyAction } from '../logic/keys';
  import { listApiKeys, type CreateApiKeyPayload } from '../services/keys-api';
  import ApiKeyForm from './ApiKeyForm.svelte';
  import ApiKeyTable from './ApiKeyTable.svelte';
  import './KeysPage.css';

  let apiKeys: ApiKeyMeta[] = $state([]);
  let editing: ApiKeyMeta | null = $state(null);
  let loading = $state(true);
  let ui = $state(createActionState());

  async function loadKeys() {
    loading = true;
    const res = await listApiKeys();
    loading = false;
    apiKeys = res.apiKeys;
    if (res.error) ui.errorMsg = res.error;
  }

  onMount(() => {
    void loadKeys();
  });

  async function handleSave(payload: CreateApiKeyPayload) {
    await saveKeyAction(ui, editing?.id ?? null, payload, async () => {
      editing = null;
      await loadKeys();
    });
  }

  async function handleDelete(id: string) {
    await deleteKeyAction(ui, id, async () => {
      if (editing?.id === id) editing = null;
      await loadKeys();
    });
  }
</script>

<div class="keys-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  <ApiKeyForm
    {editing}
    busy={ui.busy}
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
