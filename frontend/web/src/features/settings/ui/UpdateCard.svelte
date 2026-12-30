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

<section class="settings-section" aria-labelledby="updates-heading">
  <h2 id="updates-heading" class="settings-kicker">
    <span>Updates</span>
    <span class="settings-kicker-meta">Current version: {currentVersionLabel(ui.build)}</span>
  </h2>

  <UpdateOutcome outcome={apply.outcome} />

  <div class="settings-row">
    <div class="settings-row-info">
      <span class="settings-row-label">Routrix release</span>
      <p class="settings-row-desc">
        Check GitHub for a newer release. GitHub is contacted only when you click.
      </p>
      <div role="status">
        {#if apply.progress}
          <p class="settings-row-desc">{apply.progress}</p>
        {:else if ui.result}
          <p class="settings-row-desc">{updateStatusText(ui.result)}</p>
        {/if}
      </div>
      {#if ui.result}
        <a class="settings-release-link" href={ui.result.notesUrl} target="_blank" rel="noreferrer">
          Release notes for {ui.result.latest}
        </a>
      {/if}
      {#if newVersion && !apply.helper?.available}
        <p class="settings-row-desc">To install it, run this in your deploy folder on the server:</p>
        <code class="settings-command">{updateCommand(newVersion)}</code>
        {#if missingHelper}
          <p class="settings-row-desc">
            To update from this page, run <code>sudo make install-updater</code> in that folder once.
          </p>
        {/if}
      {/if}
      {#if ui.buildError}
        <p class="settings-inline-error" role="alert">Could not read the version: {ui.buildError}</p>
      {/if}
      {#if apply.loadError}
        <p class="settings-inline-error" role="alert">
          Could not read the update status: {apply.loadError}
        </p>
      {/if}
    </div>

    <div class="settings-ctrl">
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
  </div>

  <StatusBanner errorMsg={ui.errorMsg} />
</section>

<UpdateDialog
  {open}
  version={newVersion}
  busy={sending}
  errorMsg={apply.errorMsg}
  onclose={() => (open = false)}
  onconfirm={(password) => void confirm(password)}
/>
