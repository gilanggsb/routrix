<script lang="ts">
  import { Search } from '@lucide/svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import ModelPickerModal from '../../dashboard/components/ModelPickerModal.svelte';
  import { buildModelPickerCatalog, type ModelPickerGroup } from '../../dashboard/logic/model-picker';
  import { fetchModelPickerCatalog } from '../../dashboard/services/model-picker-api';
  import { validateAliasDraft, type AliasEntry } from '../logic/models-pure';

  interface Props {
    open: boolean;
    editing: AliasEntry | null;
    busy: boolean;
    onsubmitAlias: (editingAlias: string | null, alias: string, target: string) => Promise<boolean>;
    onclose: () => void;
  }

  let { open, editing, busy, onsubmitAlias, onclose }: Props = $props();

  let aliasName = $state('');
  let targetModel = $state('');
  let touched = $state(false);

  let showPicker = $state(false);
  let pickerGroups: ModelPickerGroup[] = $state([]);
  let loadingCatalog = $state(false);

  $effect(() => {
    if (!open) return;
    aliasName = editing?.alias ?? '';
    targetModel = editing?.target ?? '';
    touched = false;
  });

  let validationError = $derived(touched ? validateAliasDraft(aliasName, targetModel) : '');
  let canSubmit = $derived(!validateAliasDraft(aliasName, targetModel) && !busy);

  async function openTargetPicker() {
    showPicker = true;
    loadingCatalog = true;
    const catalog = await fetchModelPickerCatalog();
    loadingCatalog = false;
    pickerGroups = buildModelPickerCatalog(catalog);
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    touched = true;
    if (validateAliasDraft(aliasName, targetModel) || busy) return;
    await onsubmitAlias(editing?.alias ?? null, aliasName.trim(), targetModel.trim());
  }
</script>

<ModalDialog {open} title={editing ? 'Edit Model Alias' : 'Create Model Alias'} {onclose}>
  <form class="combo-modal-form" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="alias-name">Alias Name</label>
      <input
        id="alias-name"
        type="text"
        bind:value={aliasName}
        placeholder="gpt-5-luna"
        oninput={() => (touched = true)}
        required
      />
      <span class="rx-field-hint">Short model name clients will send in API requests.</span>
    </div>

    <div class="rx-field">
      <label for="alias-target">Target Model</label>
      <div class="alias-target-row">
        <input
          id="alias-target"
          type="text"
          bind:value={targetModel}
          placeholder="weize/wz/gpt-6-luna"
          oninput={() => (touched = true)}
          required
        />
        <button
          type="button"
          class="rx-btn secondary small"
          disabled={busy}
          onclick={() => void openTargetPicker()}
        >
          <Search size={14} />
          <span>Choose Model</span>
        </button>
      </div>
      {#if validationError}
        <span class="combo-field-error">{validationError}</span>
      {:else}
        <span class="rx-field-hint">Pick a combo or provider model, or enter a target ID manually.</span>
      {/if}
    </div>

    <div class="rx-modal-actions">
      <button type="button" class="rx-btn secondary" onclick={onclose}>Cancel</button>
      <button type="submit" class="rx-btn" disabled={!canSubmit}>
        {editing ? 'Save Alias' : 'Create Alias'}
      </button>
    </div>
  </form>
</ModalDialog>

<ModelPickerModal
  open={showPicker}
  title="Select Target Model"
  groups={pickerGroups}
  selectedEntries={targetModel.trim() ? [targetModel.trim()] : []}
  {loadingCatalog}
  {busy}
  singleSelect={true}
  customPatternPlaceholder="Enter target model ID (e.g. weize/wz/gpt-6-luna)"
  ontoggleEntry={(entry) => {
    targetModel = entry;
    touched = true;
  }}
  onselectBatch={() => {}}
  ondeselectBatch={() => {}}
  onclose={() => (showPicker = false)}
/>
