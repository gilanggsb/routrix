<script lang="ts">
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';

  interface Props {
    open: boolean;
    busy: boolean;
    oncreate: (name: string) => Promise<boolean>;
    onclose: () => void;
  }

  let { open, busy, oncreate, onclose }: Props = $props();
  let keyName = $state('');

  $effect(() => {
    if (open) keyName = '';
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!keyName.trim() || busy) return;
    await oncreate(keyName);
  }
</script>

<ModalDialog {open} title="Create API Key" {onclose}>
  <form class="create-key-form" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="key-name">Key Name</label>
      <input
        id="key-name"
        type="text"
        bind:value={keyName}
        placeholder="Production Key"
        required
      />
    </div>
    <div class="rx-modal-actions">
      <button class="rx-btn" type="submit" disabled={!keyName.trim() || busy}>
        {busy ? 'Creating…' : 'Create'}
      </button>
      <button class="rx-btn secondary" type="button" onclick={onclose}>Cancel</button>
    </div>
  </form>
</ModalDialog>
