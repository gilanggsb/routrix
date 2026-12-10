<script lang="ts">
  import { onMount } from 'svelte';
  import { formatApiError, type ComboItem } from '../../../lib/api-client';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    deleteCombo,
    deleteModelAlias,
    fetchModelsAndCombos,
    saveCombo,
    saveModelAlias,
    type ComboPayload
  } from '../services/models-api';
  import ModelAliasForm from './ModelAliasForm.svelte';
  import ModelAliasTable from './ModelAliasTable.svelte';
  import ComboForm from './ComboForm.svelte';
  import ComboTable from './ComboTable.svelte';
  import './ModelsPage.css';

  let aliases: Record<string, string> = $state({});
  let combos: ComboItem[] = $state([]);
  let editingCombo: ComboItem | null = $state(null);
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  async function loadAll() {
    loading = true;
    const result = await fetchModelsAndCombos();
    loading = false;
    aliases = result.aliases;
    combos = result.combos;
    if (result.error) errorMsg = result.error;
  }

  onMount(() => {
    void loadAll();
  });

  async function handleSaveAlias(alias: string, model: string): Promise<boolean> {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await saveModelAlias(alias, model);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return false;
    }
    notice = `Mapped alias "${res.data.alias}" -> "${res.data.model}".`;
    await loadAll();
    return true;
  }

  async function handleDeleteAlias(alias: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await deleteModelAlias(alias);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted alias "${alias}".`;
    await loadAll();
  }

  async function handleSaveCombo(payload: ComboPayload) {
    busy = true;
    errorMsg = '';
    notice = '';
    const editingId = editingCombo?.id ?? null;
    const res = await saveCombo(editingId, payload);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingId
      ? `Updated combo "${res.data.combo.name}".`
      : `Created combo "${res.data.combo.name}".`;
    editingCombo = null;
    await loadAll();
  }

  async function handleDeleteCombo(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await deleteCombo(id);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted combo "${id}".`;
    if (editingCombo?.id === id) editingCombo = null;
    await loadAll();
  }
</script>

<div class="models-page">
  <StatusBanner {errorMsg} {notice} />

  <div class="rx-grid cols-2">
    <ModelAliasForm {busy} onsubmitAlias={handleSaveAlias} />
    <ComboForm
      editing={editingCombo}
      {busy}
      onsubmitCombo={handleSaveCombo}
      oncancel={() => (editingCombo = null)}
    />
  </div>

  <ModelAliasTable {aliases} {loading} ondelete={(alias) => void handleDeleteAlias(alias)} />
  <ComboTable
    {combos}
    {loading}
    onedit={(item) => (editingCombo = item)}
    ondelete={(id) => void handleDeleteCombo(id)}
  />
</div>
