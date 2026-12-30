<script lang="ts">
  import { Pencil, Tag, Trash2 } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import CopyButton from '../../dashboard/components/CopyButton.svelte';
  import type { AliasEntry } from '../logic/models-pure';

  interface Props {
    entry: AliasEntry;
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
    selected = false,
    busy = false,
    deleting = false,
    ontoggleSelect,
    onedit,
    ondelete,
    highlighted = false
  }: Props = $props();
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
      <strong>{entry.alias}</strong>
      <div class="combo-row-models">
        <span class="rx-muted">→</span>
        <code class="combo-model-chip">{entry.target}</code>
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
