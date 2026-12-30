<script lang="ts">
  import { onMount } from 'svelte';
  import { CircleArrowUp, RefreshCw } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    checkUpdateAction,
    createUpdateUiState,
    currentVersionLabel,
    loadBuildInfoAction,
    updateCommand,
    updateStatusText
  } from '../logic/update-check';
  import {
    loadUpdaterAction,
    startUpdateAction,
    watchUpdate,
    type ApplyUiState
  } from '../logic/update-apply';
  import UpdateDialog from './UpdateDialog.svelte';
  import UpdateOutcome from './UpdateOutcome.svelte';

  interface Props {
    apply: ApplyUiState;
    /** True while a full-page action (import database, restart, update) runs. */
    exclusive: boolean;
  }

  let { apply, exclusive }: Props = $props();

  const ui = $state(createUpdateUiState());
  const left = new AbortController();
  let open = $state(false);
  let sending = $state(false);

  let newVersion = $derived(ui.result?.updateAvailable ? ui.result.latest : '');
  let missingHelper = $derived(ui.build?.channel === 'release' && apply.helper?.available === false);

  onMount(() => {
    void loadBuildInfoAction(ui);
    void loadUpdaterAction(apply, left.signal).then(refreshAfterUpdate);
    return () => left.abort();
  });

  /** After a successful update the check result and the version are out of date. */
  async function refreshAfterUpdate() {
    if (apply.outcome?.kind !== 'succeeded') return;
    ui.result = null;
    await loadBuildInfoAction(ui);
  }

  function openDialog() {
    apply.errorMsg = '';
    open = true;
  }

  async function confirm(password: string) {
    const version = newVersion;
    sending = true;
    const run = await startUpdateAction(apply, password, version);
    sending = false;
    if (!run) return;
    open = false;
    await watchUpdate(apply, run, left.signal);
    await refreshAfterUpdate();
  }
</script>

<section class="rx-card" aria-labelledby="updates-heading">
  <div class="settings-card-header compact">
    <div class="settings-card-title">
      <CircleArrowUp size={18} class="settings-card-icon" />
      <div>
        <h2 id="updates-heading">Updates</h2>
        <p class="rx-muted settings-subtitle">
          Check GitHub for a newer Routrix release. GitHub is contacted only when you click.
        </p>
      </div>
    </div>
  </div>

  <UpdateOutcome outcome={apply.outcome} />

  <div class="backup-location-box">
    <span class="backup-location-label">Current version: {currentVersionLabel(ui.build)}</span>
    {#if ui.buildError}
      <span class="settings-modal-error" role="alert">
        Could not read the version: {ui.buildError}
      </span>
    {/if}
    <!-- Always in the page so that screen readers announce a new result or step. -->
    <div role="status">
      {#if apply.progress}
        <span class="backup-location-path">{apply.progress}</span>
      {:else if ui.result}
        <span class="backup-location-path">{updateStatusText(ui.result)}</span>
      {/if}
    </div>
    {#if ui.result}
      <a class="settings-release-link" href={ui.result.notesUrl} target="_blank" rel="noreferrer">
        Release notes for {ui.result.latest}
      </a>
    {/if}
    {#if newVersion && !apply.helper?.available}
      <span class="backup-location-path">
        To install it, run this in your deploy folder on the server:
      </span>
      <code class="settings-command">{updateCommand(newVersion)}</code>
      {#if missingHelper}
        <span class="backup-location-path">
          To update from this page, run <code>sudo make install-updater</code> in that folder once.
        </span>
      {/if}
    {/if}
    {#if apply.loadError}
      <span class="settings-modal-error" role="alert">
        Could not read the update status: {apply.loadError}
      </span>
    {/if}
  </div>

  <StatusBanner errorMsg={ui.errorMsg} />

  <div class="rx-actions">
    <Button
      variant="secondary"
      icon={RefreshCw}
      loading={ui.checking}
      loadingLabel="Checking…"
      onclick={() => void checkUpdateAction(ui)}
      disabled={exclusive || ui.checking}
    >
      Check for updates
    </Button>
    {#if newVersion && apply.helper?.available && !apply.exclusive}
      <Button icon={CircleArrowUp} onclick={openDialog} disabled={exclusive}>Update now</Button>
    {/if}
  </div>
</section>

<UpdateDialog
  {open}
  version={newVersion}
  busy={sending}
  errorMsg={apply.errorMsg}
  onclose={() => (open = false)}
  onconfirm={(password) => void confirm(password)}
/>
