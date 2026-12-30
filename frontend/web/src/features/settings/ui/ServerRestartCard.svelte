<script lang="ts">
  import { Power } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { restartServerAction, type RestartUiState } from '../logic/server-restart';
  import PasswordField from './PasswordField.svelte';

  interface Props {
    ui: RestartUiState;
    /** True while any full-page action (import database, restart) runs. */
    exclusive: boolean;
    /** Reload the page data after the server answers again. */
    onrestarted: () => Promise<void>;
  }

  let { ui, exclusive, onrestarted }: Props = $props();

  let open = $state(false);
  let password = $state('');

  function openDialog() {
    ui.errorMsg = '';
    ui.notice = '';
    password = '';
    open = true;
  }

  function closeDialog() {
    if (ui.exclusive) return;
    open = false;
    password = '';
    ui.errorMsg = '';
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (exclusive) return;
    const typed = password;
    password = '';
    const ok = await restartServerAction(ui, typed, onrestarted);
    if (ok) open = false;
  }
</script>

<section class="settings-section" aria-labelledby="server-heading">
  <h2 id="server-heading" class="settings-kicker danger">Server Process</h2>

  {#if !open}
    <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  {/if}

  <div class="settings-row">
    <div class="settings-row-info">
      <span class="settings-row-label">Restart server</span>
      <p class="settings-row-desc">
        Restart the Routrix process in place. Requests still running after 10 seconds are cut.
      </p>
    </div>
    <div class="settings-ctrl">
      <Button
        variant="danger"
        icon={Power}
        loading={ui.exclusive}
        loadingLabel="Restarting…"
        onclick={openDialog}
        disabled={exclusive}
      >
        Restart server
      </Button>
    </div>
  </div>
</section>

<ModalDialog open={open} title="Restart server" onclose={closeDialog} closeDisabled={ui.exclusive}>
  <form class="settings-modal-form" onsubmit={submit}>
    <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />

    {#if ui.restarting}
      <p class="rx-muted settings-modal-hint" role="status">
        Restarting… You will sign in again when the server answers.
      </p>
    {:else}
      <p class="rx-muted settings-modal-hint">
        The server stops taking new requests, waits up to 10 seconds for running ones, and then
        starts again with the same process ID. Sessions live in memory, so every dashboard
        session must sign in again. Confirm with your dashboard password.
      </p>
    {/if}

    <PasswordField id="restart-password" bind:value={password} disabled={exclusive} />

    <div class="rx-actions rx-modal-actions">
      <Button variant="secondary" disabled={ui.exclusive} onclick={closeDialog}>Cancel</Button>
      <Button
        type="submit"
        icon={Power}
        loading={ui.exclusive}
        loadingLabel="Restarting…"
        disabled={exclusive}
      >
        Restart server
      </Button>
    </div>
  </form>
</ModalDialog>
