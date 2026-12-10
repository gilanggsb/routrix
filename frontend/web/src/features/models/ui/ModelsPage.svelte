<script lang="ts">
  import { onMount } from 'svelte';
  import type { ComboItem } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    deleteAliasAction,
    deleteComboAction,
    saveAliasAction,
    saveComboAction
  } from '../logic/models';
  import { fetchModelsAndCombos, type ComboPayload } from '../services/models-api';
  import ModelAliasForm from './ModelAliasForm.svelte';
  import ModelAliasTable from './ModelAliasTable.svelte';
  import ComboForm from './ComboForm.svelte';
  import ComboTable from './ComboTable.svelte';
  import './ModelsPage.css';

  let aliases: Record<string, string> = $state({});
  let combos: ComboItem[] = $state([]);
  let editingCombo: ComboItem | null = $state(null);
  let loading = $state(true);
  let ui = $state(createActionState());

  async function loadAll() {
    loading = true;
    const result = await fetchModelsAndCombos();
    loading = false;
    aliases = result.aliases;
    combos = result.combos;
    if (result.error) ui.errorMsg = result.error;
  }

  onMount(() => {
    void loadAll();
  });

  async function handleSaveAlias(alias: string, model: string): Promise<boolean> {
    const res = await saveAliasAction(ui, alias, model, loadAll);
    return res.ok;
  }

  async function handleDeleteAlias(alias: string) {
    await deleteAliasAction(ui, alias, loadAll);
  }

  async function handleSaveCombo(payload: ComboPayload) {
    await saveComboAction(ui, editingCombo?.id ?? null, payload, async () => {
      editingCombo = null;
      await loadAll();
    });
  }

  async function handleDeleteCombo(id: string) {
    await deleteComboAction(ui, id, async () => {
      if (editingCombo?.id === id) editingCombo = null;
      await loadAll();
    });
  }
</script>

<div class="models-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />

  <div class="rx-grid cols-2">
    <ModelAliasForm busy={ui.busy} onsubmitAlias={handleSaveAlias} />
    <ComboForm
      editing={editingCombo}
      busy={ui.busy}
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
