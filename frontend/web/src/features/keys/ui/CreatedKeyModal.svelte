<script lang="ts">
  import CopyButton from '../../dashboard/components/CopyButton.svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';

  interface Props {
    plaintextKey: string | null;
    onclose: () => void;
  }

  let { plaintextKey, onclose }: Props = $props();
</script>

<ModalDialog open={plaintextKey !== null} title="API Key Created" {onclose}>
  <div class="created-key-body">
    <div class="created-key-warning" role="status">
      <strong>Save this key now!</strong>
      <p>
        Store this key securely. After closing this dialog, it cannot be viewed again from the API Keys list.
      </p>
    </div>

    <div class="created-key-copy-row">
      <input
        id="created-key-value"
        type="text"
        class="rx-mono created-key-input"
        value={plaintextKey ?? ''}
        readonly
        aria-label="Generated API Key"
      />
      <CopyButton
        value={plaintextKey ?? ''}
        text="Copy"
        title="Copy API Key"
        ariaLabel="Copy generated API Key"
      />
    </div>

    <Button class="full" onclick={onclose}>Done</Button>
  </div>
</ModalDialog>
