<script lang="ts">
  import { AlertTriangle, Search } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import ModelPickerModal from '../../dashboard/components/ModelPickerModal.svelte';
  import { buildModelPickerCatalog, type ModelPickerGroup } from '../../dashboard/logic/model-picker';
  import { fetchModelPickerCatalog } from '../../dashboard/services/model-picker-api';
  import { isModelMissing, validateAliasDraft, type AliasEntry } from '../logic/models-pure';

  interface Props {
    open: boolean;
    editing: AliasEntry | null;
    knownModels?: ReadonlySet<string>;
    /** This form's own save runs. Locks the form and the dialog close. */
    saving: boolean;
    onsubmitAlias: (editingAlias: string | null, alias: string, target: string) => Promise<boolean>;
    onclose: () => void;
  }

  let {
    open,
    editing,
    knownModels = new Set<string>(),
    saving,
    onsubmitAlias,
    onclose
  }: Props = $props();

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
  let targetMissing = $derived(isModelMissing(targetModel, knownModels));
  let canSubmit = $derived(!validateAliasDraft(aliasName, targetModel) && !saving);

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
    if (validateAliasDraft(aliasName, targetModel) || saving) return;
    await onsubmitAlias(editing?.alias ?? null, aliasName.trim(), targetModel.trim());
  }
</script>

<ModalDialog
  {open}
  title={editing ? 'Edit Model Alias' : 'Create Model Alias'}
  {onclose}
  closeDisabled={saving}
>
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
        <Button
          variant="secondary"
          size="sm"
          icon={Search}
          loading={loadingCatalog}
          disabled={saving}
          onclick={() => void openTargetPicker()}
        >
          Choose Model
        </Button>
      </div>
      {#if validationError}
        <span class="combo-field-error">{validationError}</span>
      {:else if targetMissing}
        <span class="inline-missing-warn" role="note">
          <AlertTriangle size={13} aria-hidden="true" />
          <span>Not in registered models</span>
        </span>
      {:else}
        <span class="rx-field-hint">Pick a combo or provider model, or enter a target ID manually.</span>
      {/if}
    </div>

    <div class="rx-modal-actions">
      <Button variant="secondary" disabled={saving} onclick={onclose}>Cancel</Button>
      <Button type="submit" loading={saving} loadingLabel="Saving…" disabled={!canSubmit}>
        {editing ? 'Save Alias' : 'Create Alias'}
      </Button>
    </div>
  </form>
</ModalDialog>

<ModelPickerModal
  open={showPicker}
  title="Select Target Model"
  groups={pickerGroups}
  selectedEntries={targetModel.trim() ? [targetModel.trim()] : []}
  {loadingCatalog}
  busy={saving}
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
