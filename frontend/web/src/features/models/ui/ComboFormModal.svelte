<script lang="ts">
  import { AlertTriangle, ArrowDown, ArrowUp, GripVertical, Layers, Plus, X } from '@lucide/svelte';
  import type { ComboItem } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import ModelPickerModal from '../../dashboard/components/ModelPickerModal.svelte';
  import { buildModelPickerCatalog, type ModelPickerGroup } from '../../dashboard/logic/model-picker';
  import { fetchModelPickerCatalog } from '../../dashboard/services/model-picker-api';
  import { generateUniqueEntityId } from '../../providers/logic/providers-pure';
  import {
    comboModelStrings,
    isModelMissing,
    moveComboModel,
    validateComboName
  } from '../logic/models-pure';
  import type { ComboPayload } from '../services/models-api';

  interface Props {
    open: boolean;
    editing: ComboItem | null;
    knownModels?: ReadonlySet<string>;
    /** This form's own save runs. Locks the form and the dialog close. */
    saving: boolean;
    onsubmitCombo: (payload: ComboPayload) => Promise<boolean>;
    onclose: () => void;
  }

  let {
    open,
    editing,
    knownModels = new Set<string>(),
    saving,
    onsubmitCombo,
    onclose
  }: Props = $props();

  let comboId = $state('');
  let name = $state('');
  let kind = $state('fallback');
  let models: string[] = $state([]);
  let touchedName = $state(false);
  let dragIndex: number | null = $state(null);

  let showPicker = $state(false);
  let pickerGroups: ModelPickerGroup[] = $state([]);
  let loadingCatalog = $state(false);

  $effect(() => {
    if (!open) return;
    if (editing) {
      comboId = editing.id;
      name = editing.name;
      kind = editing.kind || 'fallback';
      models = comboModelStrings(editing);
    } else {
      comboId = generateUniqueEntityId('combo');
      name = '';
      kind = 'fallback';
      models = [];
    }
    touchedName = false;
    dragIndex = null;
  });

  let nameError = $derived(touchedName ? validateComboName(name) : '');
  let canSubmit = $derived(!validateComboName(name) && !saving);

  async function openModelPicker() {
    showPicker = true;
    loadingCatalog = true;
    const catalog = await fetchModelPickerCatalog();
    loadingCatalog = false;
    pickerGroups = buildModelPickerCatalog({
      ...catalog,
      excludeComboName: editing?.name ?? name
    });
  }

  function toggleModelEntry(entry: string) {
    const clean = entry.trim();
    if (!clean) return;
    const exists = models.some((m) => m.toLowerCase() === clean.toLowerCase());
    models = exists
      ? models.filter((m) => m.toLowerCase() !== clean.toLowerCase())
      : [...models, clean];
  }

  function selectBatch(entries: string[]) {
    const next = [...models];
    for (const entry of entries) {
      if (!next.some((m) => m.toLowerCase() === entry.toLowerCase())) {
        next.push(entry);
      }
    }
    models = next;
  }

  function deselectBatch(entries: string[]) {
    const removeSet = new Set(entries.map((e) => e.toLowerCase()));
    models = models.filter((m) => !removeSet.has(m.toLowerCase()));
  }

  function moveItem(fromIndex: number, toIndex: number) {
    models = moveComboModel(models, fromIndex, toIndex);
  }

  function removeItem(index: number) {
    models = models.filter((_, idx) => idx !== index);
  }

  function handleDragStart(index: number) {
    dragIndex = index;
  }

  function handleDragOver(event: DragEvent) {
    event.preventDefault();
  }

  function handleDrop(targetIndex: number) {
    if (dragIndex !== null && dragIndex !== targetIndex) {
      moveItem(dragIndex, targetIndex);
    }
    dragIndex = null;
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    touchedName = true;
    if (validateComboName(name) || saving) return;
    await onsubmitCombo({
      id: comboId,
      name: name.trim(),
      kind,
      models
    });
  }
</script>

<ModalDialog
  {open}
  title={editing ? 'Edit Combo' : 'Create Combo'}
  {onclose}
  closeDisabled={saving}
>
  <form class="combo-modal-form" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="combo-name">Combo Name</label>
      <input
        id="combo-name"
        type="text"
        bind:value={name}
        placeholder="my-combo"
        oninput={() => (touchedName = true)}
        required
      />
      {#if nameError}
        <span class="combo-field-error">{nameError}</span>
      {:else}
        <span class="rx-field-hint">Only letters, numbers, -, _ and . allowed</span>
      {/if}
    </div>

    <div class="rx-field">
      <label for="combo-kind">Strategy</label>
      <select id="combo-kind" bind:value={kind}>
        <option value="fallback">Fallback — tries models in order</option>
        <option value="round-robin">Round Robin — rotates models across requests</option>
      </select>
    </div>

    <div class="combo-models-section">
      <span class="combo-section-label">Models</span>

      {#if models.length === 0}
        <div class="combo-empty-models">
          <Layers size={22} />
          <span>No models added yet</span>
        </div>
      {:else}
        <div class="combo-draft-list">
          {#each models as model, index (model + '-' + index)}
            {@const missing = isModelMissing(model, knownModels)}
            <div
              class="combo-draft-row"
              class:is-dragging={dragIndex === index}
              class:is-missing={missing}
              draggable="true"
              ondragstart={() => handleDragStart(index)}
              ondragover={handleDragOver}
              ondrop={() => handleDrop(index)}
              ondragend={() => (dragIndex = null)}
              role="listitem"
            >
              <span class="combo-drag-handle" title="Drag to reorder" aria-hidden="true">
                <GripVertical size={15} />
              </span>
              <span class="combo-draft-index">{index + 1}</span>
              <div class="combo-draft-model-wrap">
                <code class="rx-mono combo-draft-model" title={model}>{model}</code>
                {#if missing}
                  <span class="inline-missing-warn" role="note">
                    <AlertTriangle size={12} aria-hidden="true" />
                    <span>Not in registered models</span>
                  </span>
                {/if}
              </div>
              <div class="combo-draft-controls">
                <Button
                  iconOnly
                  size="sm"
                  icon={ArrowUp}
                  label={`Move ${model} up`}
                  disabled={index === 0 || saving}
                  onclick={() => moveItem(index, index - 1)}
                />
                <Button
                  iconOnly
                  size="sm"
                  icon={ArrowDown}
                  label={`Move ${model} down`}
                  disabled={index === models.length - 1 || saving}
                  onclick={() => moveItem(index, index + 1)}
                />
                <Button
                  iconOnly
                  size="sm"
                  class="danger"
                  icon={X}
                  label={`Remove ${model}`}
                  disabled={saving}
                  onclick={() => removeItem(index)}
                />
              </div>
            </div>
          {/each}
        </div>
      {/if}

      <Button
        class="combo-add-model-btn"
        icon={Plus}
        loading={loadingCatalog}
        disabled={saving}
        onclick={() => void openModelPicker()}
      >
        Add Model
      </Button>
    </div>

    <div class="rx-modal-actions">
      <Button variant="secondary" disabled={saving} onclick={onclose}>Cancel</Button>
      <Button type="submit" loading={saving} loadingLabel="Saving…" disabled={!canSubmit}>
        {editing ? 'Save' : 'Create'}
      </Button>
    </div>
  </form>
</ModalDialog>

<ModelPickerModal
  open={showPicker}
  title="Add Model to Combo"
  groups={pickerGroups}
  selectedEntries={models}
  {loadingCatalog}
  busy={saving}
  customPatternPlaceholder="Add custom model ID (e.g. openai/gpt-4o)"
  ontoggleEntry={toggleModelEntry}
  onselectBatch={selectBatch}
  ondeselectBatch={deselectBatch}
  onclose={() => (showPicker = false)}
/>
