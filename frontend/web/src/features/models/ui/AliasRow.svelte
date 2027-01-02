<script lang="ts">
  import { AlertTriangle, Pencil, Tag, Trash2 } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import CopyButton from '../../dashboard/components/CopyButton.svelte';
  import { isModelMissing, type AliasEntry } from '../logic/models-pure';

  interface Props {
    entry: AliasEntry;
    knownModels?: ReadonlySet<string>;
    selected?: boolean;
    busy?: boolean;
    /** This row's own delete (or save) runs. Shows a spinner on Delete. */
    deleting?: boolean;
    ontoggleSelect: (alias: string, checked: boolean) => void;
    onedit: (entry: AliasEntry) => void;
    ondelete: (alias: string) => void;
    highlighted?: boolean;
  }

  let {
    entry,
    knownModels = new Set<string>(),
    selected = false,
    busy = false,
    deleting = false,
    ontoggleSelect,
    onedit,
    ondelete,
    highlighted = false
  }: Props = $props();

  let missingTarget = $derived(isModelMissing(entry.target, knownModels));
</script>

<div class="combo-row-card rx-card" id={`alias-${entry.alias}`} class:models-target-highlight={highlighted} data-alias-row={entry.alias}>
  <div class="combo-row-left">
    <input
      type="checkbox"
      checked={selected}
      disabled={busy}
      aria-label={`Select ${entry.alias}`}
      onchange={(event) => ontoggleSelect(entry.alias, event.currentTarget.checked)}
    />
    <span class="combo-row-icon">
      <Tag size={17} />
    </span>
    <div class="combo-row-meta">
      <div class="combo-row-title">
        <strong>{entry.alias}</strong>
        {#if missingTarget}
          <span
            class="rx-badge combo-missing-badge"
            role="note"
            title="Target model is not in registered models"
          >
            <AlertTriangle size={12} aria-hidden="true" />
            <span>Missing target</span>
          </span>
        {/if}
      </div>
      <div class="combo-row-models">
        <span class="rx-muted">→</span>
        <code
          class="combo-model-chip"
          class:is-missing={missingTarget}
          title={missingTarget ? 'Not in registered models' : entry.target}
        >
          {#if missingTarget}<AlertTriangle size={12} aria-hidden="true" />{/if}
          <span>{entry.target}</span>
        </code>
      </div>
    </div>
  </div>

  <div class="combo-row-right">
    <div class="combo-row-actions">
      <CopyButton
        value={entry.alias}
        title="Copy alias name"
        ariaLabel={`Copy ${entry.alias}`}
      />
      <Button
        iconOnly
        icon={Pencil}
        label={`Edit ${entry.alias}`}
        disabled={busy}
        onclick={() => onedit(entry)}
      />
      <Button
        iconOnly
        class="danger"
        icon={Trash2}
        label={`Delete ${entry.alias}`}
        loading={deleting}
        disabled={busy}
        onclick={() => ondelete(entry.alias)}
      />
    </div>
  </div>
</div>
