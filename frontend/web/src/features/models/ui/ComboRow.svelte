<script lang="ts">
  import { AlertTriangle, Layers, Pencil, Trash2 } from '@lucide/svelte';
  import type { ComboItem } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import CopyButton from '../../dashboard/components/CopyButton.svelte';
  import { comboModelStrings, isModelMissing } from '../logic/models-pure';

  interface Props {
    combo: ComboItem;
    knownModels?: ReadonlySet<string>;
    selected?: boolean;
    busy?: boolean;
    /** This row's own delete (or save) runs. Shows a spinner on Delete. */
    deleting?: boolean;
    ontoggleSelect: (id: string, checked: boolean) => void;
    onstrategyChange: (combo: ComboItem, nextKind: string) => void;
    onedit: (combo: ComboItem) => void;
    ondelete: (id: string) => void;
    highlighted?: boolean;
  }

  let {
    combo,
    knownModels = new Set<string>(),
    selected = false,
    busy = false,
    deleting = false,
    ontoggleSelect,
    onstrategyChange,
    onedit,
    ondelete,
    highlighted = false
  }: Props = $props();

  let models = $derived(comboModelStrings(combo));
  let missingCount = $derived(models.filter((modelName) => isModelMissing(modelName, knownModels)).length);
  let visibleModels = $derived(models.slice(0, 3));
  let extraCount = $derived(Math.max(0, models.length - 3));
</script>

<div class="combo-row-card rx-card" id={`combo-${combo.id}`} class:models-target-highlight={highlighted} data-combo-row={combo.name}>
  <div class="combo-row-left">
    <input
      type="checkbox"
      checked={selected}
      disabled={busy}
      aria-label={`Select ${combo.name}`}
      onchange={(event) => ontoggleSelect(combo.id, event.currentTarget.checked)}
    />
    <span class="combo-row-icon">
      <Layers size={18} />
    </span>
    <div class="combo-row-meta">
      <div class="combo-row-title">
        <strong>{combo.name}</strong>
        {#if missingCount > 0}
          <span
            class="rx-badge combo-missing-badge"
            role="note"
            title="Some models in this combo are no longer registered"
          >
            <AlertTriangle size={12} aria-hidden="true" />
            <span>{missingCount} missing</span>
          </span>
        {/if}
      </div>
      <div class="combo-row-models">
        {#if models.length === 0}
          <span class="rx-muted">No models configured</span>
        {:else}
          {#each visibleModels as modelName}
            {@const missing = isModelMissing(modelName, knownModels)}
            <code
              class="combo-model-chip"
              class:is-missing={missing}
              title={missing ? 'Not in registered models' : modelName}
            >
              {#if missing}<AlertTriangle size={12} aria-hidden="true" />{/if}
              <span>{modelName}</span>
            </code>
          {/each}
          {#if extraCount > 0}
            <span class="rx-muted">+{extraCount} more</span>
          {/if}
        {/if}
      </div>
    </div>
  </div>

  <div class="combo-row-right">
    <select
      class="combo-strategy-select"
      value={combo.kind || 'fallback'}
      disabled={busy}
      aria-label={`Strategy for ${combo.name}`}
      onchange={(event) => onstrategyChange(combo, event.currentTarget.value)}
    >
      <option value="fallback">Fallback — try in order</option>
      <option value="round-robin">Round Robin — rotate</option>
    </select>

    <div class="combo-row-actions">
      <CopyButton
        value={combo.name}
        title="Copy combo name"
        ariaLabel={`Copy ${combo.name}`}
      />
      <Button
        iconOnly
        icon={Pencil}
        label={`Edit ${combo.name}`}
        disabled={busy}
        onclick={() => onedit(combo)}
      />
      <Button
        iconOnly
        class="danger"
        icon={Trash2}
        label={`Delete ${combo.name}`}
        loading={deleting}
        disabled={busy}
        onclick={() => ondelete(combo.id)}
      />
    </div>
  </div>
</div>
