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

  interface Props {
    /** True while a full-page action (import database, restart) runs. */
    exclusive: boolean;
  }

  let { exclusive }: Props = $props();

  const ui = $state(createUpdateUiState());

  onMount(() => {
    void loadBuildInfoAction(ui);
  });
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

  <div class="backup-location-box">
    <span class="backup-location-label">Current version: {currentVersionLabel(ui.build)}</span>
    {#if ui.buildError}
      <span class="settings-modal-error" role="alert">
        Could not read the version: {ui.buildError}
      </span>
    {/if}
    <!-- Always in the page so that screen readers announce a new result. -->
    <div role="status">
      {#if ui.result}
        <span class="backup-location-path">{updateStatusText(ui.result)}</span>
      {/if}
    </div>
    {#if ui.result}
      <a class="settings-release-link" href={ui.result.notesUrl} target="_blank" rel="noreferrer">
        Release notes for {ui.result.latest}
      </a>
    {/if}
    {#if ui.result?.updateAvailable}
      <span class="backup-location-path">
        To install it, run this in your deploy folder on the server:
      </span>
      <code class="settings-command">{updateCommand(ui.result.latest)}</code>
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
  </div>
</section>
