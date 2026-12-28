<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Check, Copy, Trash2 } from '@lucide/svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { formatEntriesText } from '../logic/console-log-view';
  import { CONSOLE_LOG_CLIENT_CAP } from '../logic/console-log.ts';
  import { ConsoleLogState } from '../state/console-log-state.svelte';
  import LogHistogram from './LogHistogram.svelte';
  import QueryBar from './QueryBar.svelte';
  import RequestSheet from './RequestSheet.svelte';
  import RequestTable from './RequestTable.svelte';
  import SystemTable from './SystemTable.svelte';
  import './ConsoleLogPage.css';

  const log = new ConsoleLogState();

  let pageEl: HTMLElement | undefined = $state();
  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  let connectionLabel = $derived(
    log.connection === 'connected'
      ? 'Connected'
      : log.connection === 'reconnecting'
        ? 'Reconnecting…'
        : 'Connecting…'
  );
  let statusAnnouncement = $derived(`${connectionLabel}${log.paused ? ', paused' : ''}`);
  let hasFilters = $derived(log.chips.length > 0 || log.input.trim() !== '');

  onMount(() => {
    const unsubscribe = log.mount();
    return () => {
      unsubscribe();
      if (copyTimer) clearTimeout(copyTimer);
    };
  });

  async function copyVisible() {
    const text = formatEntriesText(log.visibleLines);
    if (!text) return;
    try {
      await navigator.clipboard?.writeText(text);
    } catch {
      // Ignore clipboard failures in restricted contexts.
    }
    copied = true;
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copied = false;
    }, 1500);
  }

  /** Close the sheet and return focus to the row that opened it. */
  async function closeSheet() {
    const selector =
      log.selectedRequestId !== null
        ? `[data-request-id="${CSS.escape(log.selectedRequestId)}"]`
        : `[data-system-seq="${log.selectedSystemSeq}"]`;
    log.selectRequest(null);
    await tick();
    pageEl?.querySelector<HTMLElement>(selector)?.focus();
  }

  function onBodyKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && log.sheet) closeSheet();
  }
</script>

<section class="cl-page" aria-label="Console log" bind:this={pageEl}>
  <StatusBanner notice={log.ui.notice} />
  <ErrorToast
    message={log.activeError?.message ?? ''}
    ondismiss={() => log.dismissError(log.activeError)}
  />

  <div class="cl-head">
    <span class="cl-conn" class:ok={log.connection === 'connected'}>
      <span class="cl-dot" aria-hidden="true"></span>
      {connectionLabel}
    </span>
    <div class="cl-actions">
      <button
        type="button"
        class="cl-live"
        class:off={log.paused}
        aria-pressed={!log.paused}
        title={log.paused ? 'Resume live updates' : 'Pause live updates'}
        onclick={log.togglePause}
      >
        <i aria-hidden="true"></i>{log.paused ? 'Paused' : 'Live'}
      </button>
      <button
        type="button"
        class="rx-btn secondary small"
        aria-label="Copy visible lines"
        disabled={log.visibleLines.length === 0}
        onclick={copyVisible}
      >
        {#if copied}
          <Check size={15} aria-hidden="true" />
          <span>Copied</span>
        {:else}
          <Copy size={15} aria-hidden="true" />
          <span>Copy</span>
        {/if}
      </button>
      <button
        type="button"
        class="rx-btn danger small"
        aria-label="Clear console log"
        disabled={log.ui.busy}
        onclick={log.requestClear}
      >
        <Trash2 size={15} aria-hidden="true" />
        <span>Clear</span>
      </button>
    </div>
  </div>

  <p class="cl-sr-only" aria-live="polite" aria-atomic="true">{statusAnnouncement}</p>

  <div class="cl-card">
    <div class="cl-bar">
      <div class="cl-tabs" role="tablist" aria-label="Log view">
        <button
          type="button"
          class="cl-tab"
          role="tab"
          aria-selected={log.tab === 'requests'}
          onclick={() => log.showTab('requests')}
        >
          Requests <small>{log.requests.length}</small>
        </button>
        <button
          type="button"
          class="cl-tab"
          role="tab"
          aria-selected={log.tab === 'system'}
          onclick={() => log.showTab('system')}
        >
          System <small>{log.systemLines.length}</small>
        </button>
      </div>
      <QueryBar
        chips={log.chips}
        bind:value={log.input}
        oncommit={log.commitInput}
        onremove={log.removeChip}
      />
    </div>

    <LogHistogram buckets={log.histogram} lineCount={log.entries.length} />

    {#if log.paused}
      <div class="cl-paused" role="status">
        <span>
          {log.pendingRequestCount} new {log.pendingRequestCount === 1 ? 'request' : 'requests'} waiting
        </span>
        <button type="button" class="rx-btn secondary small" onclick={log.resume}>
          Resume &amp; show
        </button>
      </div>
    {/if}

    {#if log.dropped > 0}
      <div class="cl-dropped">
        <span>{log.dropped} lines were skipped (the stream was too slow).</span>
        <button type="button" class="cl-link" onclick={log.dismissDropped}>Dismiss</button>
      </div>
    {/if}

    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="cl-body" class:open={log.sheet !== null} onkeydown={onBodyKeydown}>
      <div class="cl-scroll" role="tabpanel" aria-label={log.tab === 'requests' ? 'Requests' : 'System'}>
        {#if log.tab === 'requests'}
          {#if log.requests.length === 0}
            <div class="cl-empty">
              {#if hasFilters}
                <p class="cl-empty-title">No requests match</p>
                <p>Remove a filter or wait for traffic.</p>
              {:else}
                <p class="cl-empty-title">No requests yet</p>
                <p>Requests appear here live when Routrix handles traffic.</p>
              {/if}
            </div>
          {:else}
            <RequestTable
              groups={log.requests}
              selectedId={log.selectedRequestId}
              onselect={log.selectRequest}
            />
          {/if}
        {:else if log.systemLines.length === 0}
          <div class="cl-empty">
            <p class="cl-empty-title">No system lines</p>
            <p>Lines that do not belong to a request, such as startup and health events, show here.</p>
          </div>
        {:else}
          <SystemTable
            entries={log.systemLines}
            selectedSeq={log.selectedSystemSeq}
            onselect={log.selectSystem}
          />
        {/if}
      </div>

      {#if log.sheet}
        <RequestSheet sheet={log.sheet} onclose={closeSheet} onfilter={log.filterByKey} />
      {/if}
    </div>

    <div class="cl-foot">
      <span>
        {log.tab === 'requests'
          ? `${log.requests.length} requests, newest on top`
          : `${log.systemLines.length} system lines, newest on top`}
      </span>
      <span>Buffer: {log.entries.length} / {CONSOLE_LOG_CLIENT_CAP} lines</span>
    </div>
  </div>
</section>

<ModalDialog
  open={log.confirmingClear}
  title="Clear console log?"
  onclose={log.cancelClear}
  closeDisabled={log.ui.busy}
>
  <p class="cl-confirm-copy">
    This removes all buffered log lines on the server and in this view. It cannot be undone.
  </p>
  <div class="rx-actions rx-modal-actions">
    <button
      type="button"
      class="rx-btn secondary"
      disabled={log.ui.busy}
      onclick={log.cancelClear}
    >
      Cancel
    </button>
    <button type="button" class="rx-btn danger" disabled={log.ui.busy} onclick={log.clear}>
      {log.ui.busy ? 'Clearing…' : 'Clear log'}
    </button>
  </div>
</ModalDialog>
