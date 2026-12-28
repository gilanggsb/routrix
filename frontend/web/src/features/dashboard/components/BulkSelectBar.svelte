<script lang="ts">
  import { Trash2 } from '@lucide/svelte';
  import Button from './Button.svelte';

  interface Props {
    selectedCount: number;
    allSelected: boolean;
    label: string;
    busy?: boolean;
    /** The delete action runs. Shows a spinner on the delete button. */
    deleting?: boolean;
    ontoggleAll: (checked: boolean) => void;
    ondeleteSelected: () => void;
  }

  let {
    selectedCount,
    allSelected,
    label,
    busy = false,
    deleting = false,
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
    <Button
      variant="danger"
      size="sm"
      icon={Trash2}
      loading={deleting}
      disabled={busy}
      onclick={ondeleteSelected}
    >
      {allSelected ? `Delete All (${selectedCount})` : `Delete Selected (${selectedCount})`}
    </Button>
  {/if}
</div>
