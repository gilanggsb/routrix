<script lang="ts">
  import { CircleArrowUp } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import PasswordField from './PasswordField.svelte';

  interface Props {
    open: boolean;
    version: string;
    /** True while the request is sent. */
    busy: boolean;
    errorMsg: string;
    onclose: () => void;
    onconfirm: (password: string) => void;
  }

  let { open, version, busy, errorMsg, onclose, onconfirm }: Props = $props();

  let password = $state('');

  function close() {
    password = '';
    onclose();
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    const typed = password;
    password = '';
    onconfirm(typed);
  }
</script>

<ModalDialog {open} title="Update Routrix" onclose={close} closeDisabled={busy}>
  <form class="settings-modal-form" onsubmit={submit}>
    <StatusBanner {errorMsg} />

    <p class="rx-muted settings-modal-hint">
      The server installs version {version}. It stops while its data is backed up, and restores the
      previous version if the new one does not start. Every dashboard session must sign in again.
      Confirm with your dashboard password.
    </p>

    <PasswordField id="update-password" bind:value={password} disabled={busy} />

    <div class="rx-actions rx-modal-actions">
      <Button variant="secondary" disabled={busy} onclick={close}>Cancel</Button>
      <Button
        type="submit"
        icon={CircleArrowUp}
        loading={busy}
        loadingLabel="Updating…"
        disabled={busy}
      >
        Update now
      </Button>
    </div>
  </form>
</ModalDialog>
