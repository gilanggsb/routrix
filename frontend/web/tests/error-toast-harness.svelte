<script lang="ts">
  import DashboardShell from '../src/features/dashboard/components/DashboardShell.svelte';
  import ModalDialog from '../src/features/dashboard/components/ModalDialog.svelte';
  import ErrorToast from '../src/features/dashboard/ui/ErrorToast.svelte';
  import SuccessToast from '../src/features/dashboard/ui/SuccessToast.svelte';
  import StatusBanner from '../src/features/dashboard/ui/StatusBanner.svelte';

  let mounted = $state(true);
  let message = $state('');
  let successMessage = $state('');
  let successDurationMs = $state(4500);
  let title = $state<string | undefined>(undefined);
  let actionLabel = $state<string | undefined>(undefined);
  let includeActionCallback = $state(false);
  let notice = $state('');
  let actionCount = $state(0);
  let dismissCount = $state(0);
  let bottomClicks = $state(0);
  let showRemovableTrigger = $state(true);
  let modalOpen = $state(false);
  let longPage = $state(true);

  const LONG_MESSAGE = Array.from(
    { length: 24 },
    (_, i) => `Line ${i + 1}: Upstream gateway timed out while contacting provider endpoint.`
  ).join(' ') + ' END_OF_ERROR_MESSAGE';

  const LONG_ACTION_LABEL =
    'Reload provider catalog and inspect upstream gateway diagnostics now without retrying mutations — END_OF_ACTION_LABEL';

  function handleAction() {
    actionCount += 1;
  }

  function handleDismiss() {
    dismissCount += 1;
    message = '';
  }

  function showBasicError() {
    title = undefined;
    actionLabel = undefined;
    includeActionCallback = false;
    message = 'Failed to load provider catalog.';
  }

  function showActionError() {
    title = 'Failed to load providers';
    actionLabel = 'Reload list';
    includeActionCallback = true;
    message = 'Provider list could not be loaded right now.';
  }

  function showLabelOnlyAction() {
    title = 'Incomplete action';
    actionLabel = 'Orphan action';
    includeActionCallback = false;
    message = 'Action callback omitted.';
  }

  function showCallbackOnlyAction() {
    title = 'Incomplete action';
    actionLabel = '';
    includeActionCallback = true;
    message = 'Action label omitted.';
  }

  function showLongMessage() {
    title = 'Request failed';
    actionLabel = 'Reload list';
    includeActionCallback = true;
    message = LONG_MESSAGE;
  }

  function showLongAction() {
    title = 'Action wrapping test';
    actionLabel = LONG_ACTION_LABEL;
    includeActionCallback = true;
    message = 'Short context message that must remain readable next to a long action label.';
  }

  function triggerFromRemovable() {
    title = undefined;
    actionLabel = undefined;
    includeActionCallback = false;
    message = 'Triggered before row removal.';
    showRemovableTrigger = false;
  }
</script>

<DashboardShell
  title="Error Toast Harness"
  subtitle="Controlled shell environment for ErrorToast geometry, focus, and interaction tests."
>
  <div class="harness-page">
    <StatusBanner notice={notice} />

    {#if mounted}
      <ErrorToast
        {message}
        {title}
        {actionLabel}
        onaction={includeActionCallback ? handleAction : undefined}
        ondismiss={handleDismiss}
      />
      <SuccessToast
        message={successMessage}
        durationMs={successDurationMs}
        ondismiss={() => (successMessage = '')}
      />
    {/if}

    <section class="rx-card harness-controls" aria-labelledby="harness-heading">
      <h2 id="harness-heading">Toast Controls</h2>
      <div class="rx-actions">
        <button id="trigger-basic" data-testid="show-basic-error" type="button" class="rx-btn" onclick={showBasicError}>
          Trigger basic error
        </button>
        <button
          data-testid="show-success-toast"
          type="button"
          class="rx-btn secondary"
          onclick={() => {
            successDurationMs = 4500;
            successMessage = 'Settings saved.';
          }}
        >
          Show success toast
        </button>
        <button
          data-testid="show-short-success"
          type="button"
          class="rx-btn secondary"
          onclick={() => {
            successDurationMs = 300;
            successMessage = 'Quick save.';
          }}
        >
          Show short success toast
        </button>
        <button id="trigger-action" type="button" class="rx-btn secondary" onclick={showActionError}>
          Trigger error with action
        </button>
        <button
          id="trigger-label-only"
          type="button"
          class="rx-btn secondary"
          onclick={showLabelOnlyAction}
        >
          Trigger label only
        </button>
        <button
          id="trigger-callback-only"
          type="button"
          class="rx-btn secondary"
          onclick={showCallbackOnlyAction}
        >
          Trigger callback only
        </button>
        <button id="trigger-long-msg" type="button" class="rx-btn secondary" onclick={showLongMessage}>
          Trigger long message
        </button>
        <button
          id="trigger-long-action"
          type="button"
          class="rx-btn secondary"
          onclick={showLongAction}
        >
          Trigger long action
        </button>
        {#if showRemovableTrigger}
          <button
            id="trigger-removable"
            type="button"
            class="rx-btn danger"
            onclick={triggerFromRemovable}
          >
            Trigger and remove
          </button>
        {/if}
        <button
          id="show-notice"
          type="button"
          class="rx-btn secondary"
          onclick={() => (notice = 'Saved successfully.')}
        >
          Show notice
        </button>
        <button
          id="open-modal"
          type="button"
          class="rx-btn secondary"
          onclick={() => (modalOpen = true)}
        >
          Open modal
        </button>
        <button
          id="toggle-mount"
          type="button"
          class="rx-btn secondary"
          onclick={() => (mounted = !mounted)}
        >
          Toggle toast mount
        </button>
        <button
          id="toggle-long-page"
          type="button"
          class="rx-btn secondary"
          onclick={() => (longPage = !longPage)}
        >
          Toggle spacer
        </button>
      </div>
      <p class="rx-muted">
        Action clicks: <span id="action-count">{actionCount}</span> · Dismisses:
        <span id="dismiss-count">{dismissCount}</span> · Bottom clicks:
        <span id="bottom-clicks">{bottomClicks}</span>
      </p>
    </section>

    {#if longPage}
      <section class="rx-card harness-spacer" aria-label="Long content section">
        <p class="rx-muted">Filler content to verify scroll clearance and hit-testing.</p>
      </section>
    {/if}

    <div class="harness-bottom-bar">
      <button
        id="bottom-right-control"
        type="button"
        class="rx-btn harness-bottom-btn"
        onclick={() => (bottomClicks += 1)}
      >
        Bottom right action
      </button>
    </div>

    <ModalDialog open={modalOpen} title="Sample Modal" onclose={() => (modalOpen = false)}>
      <p>Modal content should sit above ErrorToast and own Escape.</p>
      <button id="modal-close-btn" type="button" class="rx-btn" onclick={() => (modalOpen = false)}>
        Done
      </button>
    </ModalDialog>
  </div>
</DashboardShell>

<style>
  .harness-page {
    display: grid;
    gap: 1.25rem;
  }

  .harness-spacer {
    min-height: 48rem;
  }

  .harness-bottom-bar {
    display: flex;
    justify-content: flex-end;
  }

  .harness-bottom-btn {
    min-height: 2.75rem;
  }
</style>
