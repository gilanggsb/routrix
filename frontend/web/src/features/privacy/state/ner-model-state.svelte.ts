import {
  deleteNerModel,
  fetchNerStatus,
  startNerDownload
} from '../../settings/services/privacy-ner-api';
import {
  createActionState,
  isPending,
  runApiAction
} from '../../dashboard/logic/action-runner';
import {
  buildNerConfirmDetails,
  downloadProgress,
  isNerPollingState,
  nerDownloadLabel,
  type NerStatusResponse
} from '../logic/ner-format';

export interface NerModelDeps {
  /** True only when the settings page runs a full-page action (import database, restart). */
  locked: () => boolean;
  /** Saved idle unload minutes, shown in the confirm dialog. */
  idleUnloadMinutes: () => number;
  /** A download finished: the draft switches name and address detection on. */
  ondownloaded: () => void;
  pollIntervalMs?: number;
}

const DEFAULT_POLL_MS = 750;

/**
 * Model status, polling and the immediate actions (download, cancel, remove) for the
 * "names and addresses" row. Settings (on or off, sensitivity, memory) are drafts elsewhere.
 */
export function createNerModelState(deps: NerModelDeps) {
  let status = $state<NerStatusResponse | null>(null);
  let loading = $state(true);
  let loadError = $state('');
  let confirmDialogOpen = $state(false);
  let removeDialogOpen = $state(false);
  const ui = $state(createActionState());

  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let pollInFlight = false;
  let destroyed = false;

  let actionBusy = $derived(isPending(ui, 'ner'));
  let isBusy = $derived(deps.locked() || actionBusy);
  let error = $derived(ui.errorMsg || loadError);
  let confirmDetails = $derived(buildNerConfirmDetails(status, deps.idleUnloadMinutes()));
  let progress = $derived(downloadProgress(status?.bytes, status?.total));
  let downloadLabel = $derived(nerDownloadLabel(status));

  function stopPolling(): void {
    if (pollTimer !== null) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  function syncPolling(next: NerStatusResponse | null): void {
    if (destroyed || !isNerPollingState(next?.state)) {
      stopPolling();
      return;
    }
    if (pollTimer === null) {
      pollTimer = setInterval(() => void pollStatus(), deps.pollIntervalMs ?? DEFAULT_POLL_MS);
    }
  }

  async function pollStatus(): Promise<void> {
    if (destroyed || pollInFlight) return;
    pollInFlight = true;
    try {
      const res = await fetchNerStatus();
      if (destroyed) return;
      if (res.ok) {
        status = res.data;
        loadError = '';
        syncPolling(res.data);
      } else {
        loadError = res.error;
        stopPolling();
      }
    } finally {
      pollInFlight = false;
    }
  }

  async function loadStatus(): Promise<void> {
    loading = true;
    loadError = '';
    const res = await fetchNerStatus();
    if (destroyed) return;
    loading = false;
    if (res.ok) {
      status = res.data;
      syncPolling(res.data);
    } else {
      loadError = res.error;
    }
  }

  function mount(): () => void {
    destroyed = false;
    void loadStatus();
    return () => {
      destroyed = true;
      stopPolling();
    };
  }

  /** One model action under the shared `ner` lock. The status in the answer replaces the old one. */
  async function act(
    name: string,
    call: () => ReturnType<typeof startNerDownload>
  ): Promise<boolean> {
    const result = await runApiAction(ui, `ner:${name}`, call, {
      successNotice: '',
      onSuccess: (next) => {
        if (destroyed) return;
        status = next;
        syncPolling(next);
      }
    });
    return result.ok && !destroyed;
  }

  function openConfirmDialog(): void {
    if (isBusy) return;
    ui.errorMsg = '';
    confirmDialogOpen = true;
  }

  function closeConfirmDialog(): void {
    if (!actionBusy) confirmDialogOpen = false;
  }

  async function confirmDownload(): Promise<void> {
    if (isBusy) return;
    const ok = await act('download', startNerDownload);
    confirmDialogOpen = false;
    if (ok) deps.ondownloaded();
  }

  async function retryDownload(): Promise<void> {
    if (!isBusy) await act('retry', startNerDownload);
  }

  async function cancelDownload(): Promise<void> {
    if (!isBusy) await act('cancel', deleteNerModel);
  }

  function openRemoveDialog(): void {
    if (isBusy) return;
    ui.errorMsg = '';
    removeDialogOpen = true;
  }

  function closeRemoveDialog(): void {
    if (!actionBusy) removeDialogOpen = false;
  }

  async function confirmRemove(): Promise<void> {
    if (isBusy) return;
    await act('remove', deleteNerModel);
    removeDialogOpen = false;
  }

  return {
    get status() { return status; },
    get loading() { return loading; },
    get isBusy() { return isBusy; },
    get error() { return error; },
    get confirmDialogOpen() { return confirmDialogOpen; },
    get removeDialogOpen() { return removeDialogOpen; },
    get confirmDetails() { return confirmDetails; },
    get progress() { return progress; },
    get downloadLabel() { return downloadLabel; },
    isRunning: (name: string) => isPending(ui, `ner:${name}`),
    mount,
    openConfirmDialog,
    closeConfirmDialog,
    confirmDownload,
    retryDownload,
    cancelDownload,
    openRemoveDialog,
    closeRemoveDialog,
    confirmRemove
  };
}
