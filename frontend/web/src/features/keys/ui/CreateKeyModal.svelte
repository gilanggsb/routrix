<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';

  interface Props {
    open: boolean;
    /** The create request runs. Locks the form and the dialog close. */
    saving: boolean;
    oncreate: (name: string) => Promise<boolean>;
    onclose: () => void;
  }

  let { open, saving, oncreate, onclose }: Props = $props();
  let keyName = $state('');

  $effect(() => {
    if (open) keyName = '';
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!keyName.trim() || saving) return;
    await oncreate(keyName);
  }
</script>

<ModalDialog {open} title="Create API Key" {onclose} closeDisabled={saving}>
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
      <Button type="submit" loading={saving} loadingLabel="Creating…" disabled={!keyName.trim()}>
        Create
      </Button>
      <Button variant="secondary" disabled={saving} onclick={onclose}>Cancel</Button>
    </div>
  </form>
</ModalDialog>
