<script lang="ts">
  import { Check, Copy, Pencil, Tag, Trash2 } from '@lucide/svelte';
  import type { AliasEntry } from '../logic/models-pure';

  interface Props {
    entry: AliasEntry;
    selected?: boolean;
    busy?: boolean;
    ontoggleSelect: (alias: string, checked: boolean) => void;
    onedit: (entry: AliasEntry) => void;
    ondelete: (alias: string) => void;
  }

  let {
    entry,
    selected = false,
    busy = false,
    ontoggleSelect,
    onedit,
    ondelete
  }: Props = $props();

  let copied = $state(false);

  async function handleCopy() {
    try {
      await navigator.clipboard?.writeText(entry.alias);
    } catch {
      // Ignore clipboard failures in restricted contexts
    }
    copied = true;
    setTimeout(() => {
      copied = false;
    }, 1500);
  }
</script>

<div class="combo-row-card rx-card" data-alias-row={entry.alias}>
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
      <button
        type="button"
        class="rx-icon-btn"
        title={copied ? 'Copied!' : 'Copy alias name'}
        aria-label={`Copy ${entry.alias}`}
        onclick={() => void handleCopy()}
      >
        {#if copied}
          <Check size={16} />
        {:else}
          <Copy size={16} />
        {/if}
      </button>
      <button
        type="button"
        class="rx-icon-btn"
        title="Edit alias"
        aria-label={`Edit ${entry.alias}`}
        disabled={busy}
        onclick={() => onedit(entry)}
      >
        <Pencil size={16} />
      </button>
      <button
        type="button"
        class="rx-icon-btn danger"
        title="Delete alias"
        aria-label={`Delete ${entry.alias}`}
        disabled={busy}
        onclick={() => ondelete(entry.alias)}
      >
        <Trash2 size={16} />
      </button>
    </div>
  </div>
</div>
