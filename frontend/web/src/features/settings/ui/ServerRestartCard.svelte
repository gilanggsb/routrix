<script lang="ts">
  import { KeyRound, Power, Server } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { restartServerAction, type RestartUiState } from '../logic/server-restart';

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

<section class="rx-card" aria-labelledby="server-heading">
  <div class="settings-card-header compact">
    <div class="settings-card-title">
      <Server size={18} class="settings-card-icon" />
      <div>
        <h2 id="server-heading">Server</h2>
        <p class="rx-muted settings-subtitle">
          Restart the Routrix process in place. Memory used by the NER model is released. Requests
          still running after 10 seconds are cut.
        </p>
      </div>
    </div>
  </div>

  {#if !open}
    <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  {/if}

  <div class="rx-actions">
    <Button
      variant="secondary"
      icon={Power}
      loading={ui.exclusive}
      loadingLabel="Restarting…"
      onclick={openDialog}
      disabled={exclusive}
    >
      Restart server
    </Button>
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

    <div class="rx-field">
      <label for="restart-password">
        <KeyRound size={13} class="inline-label-icon" />
        <span>Dashboard Password</span>
      </label>
      <input
        id="restart-password"
        type="password"
        autocomplete="current-password"
        placeholder="Enter dashboard password"
        bind:value={password}
        disabled={exclusive}
      />
    </div>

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
