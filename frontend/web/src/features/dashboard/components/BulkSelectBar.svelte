<script lang="ts">
  import { Trash2 } from '@lucide/svelte';

  interface Props {
    selectedCount: number;
    allSelected: boolean;
    label: string;
    busy?: boolean;
    ontoggleAll: (checked: boolean) => void;
    ondeleteSelected: () => void;
  }

  let {
    selectedCount,
    allSelected,
    label,
    busy = false,
    ontoggleAll,
    ondeleteSelected
  }: Props = $props();
</script>

<div class="rx-select-bar">
  <label class="rx-select-all">
    <input
      type="checkbox"
      checked={allSelected}
      disabled={busy}
      onchange={(event) => ontoggleAll(event.currentTarget.checked)}
    />
    <span>{label}</span>
  </label>

  {#if selectedCount > 0}
    <button
      type="button"
      class="rx-btn danger small"
      disabled={busy}
      onclick={ondeleteSelected}
    >
      <Trash2 size={14} />
      <span>
        {allSelected ? `Delete All (${selectedCount})` : `Delete Selected (${selectedCount})`}
      </span>
    </button>
  {/if}
</div>
