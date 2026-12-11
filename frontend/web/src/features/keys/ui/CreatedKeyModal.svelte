<script lang="ts">
  import { Check, Copy } from '@lucide/svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';

  interface Props {
    plaintextKey: string | null;
    onclose: () => void;
  }

  let { plaintextKey, onclose }: Props = $props();
  let copied = $state(false);

  $effect(() => {
    if (plaintextKey) copied = false;
  });

  async function handleCopy() {
    if (!plaintextKey) return;
    try {
      await navigator.clipboard?.writeText(plaintextKey);
    } catch {
      // Ignore clipboard failures in restricted contexts
    }
    copied = true;
    setTimeout(() => {
      copied = false;
    }, 1500);
  }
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
      <button type="button" class="rx-btn secondary" onclick={() => void handleCopy()}>
        {#if copied}
          <Check size={16} />
          <span>Copied!</span>
        {:else}
          <Copy size={16} />
          <span>Copy</span>
        {/if}
      </button>
    </div>

    <button type="button" class="rx-btn full" onclick={onclose}>Done</button>
  </div>
</ModalDialog>
