import {
  clonePrivacyNer,
  type PrivacyFirewallConfig,
  type PrivacyNerConfig
} from '../../settings/logic/privacy-pure';
import {
  deleteNerModel,
  fetchNerStatus,
  startNerDownload
} from '../../settings/services/privacy-ner-api';
import type { ApiCallResult } from '../../../lib/api-client';
import {
  buildNerConfirmDetails,
  downloadProgress,
  isNerPollingState,
  nerStatusBadge,
  type NerStatusResponse
} from '../logic/ner-format';
import {
  formatThresholdInput,
  thresholdsChanged,
  validateNerThresholds,
  type NerThresholdErrors
} from '../logic/ner-thresholds';

export interface NerStateDeps {
  policy: () => PrivacyFirewallConfig;
  busy: () => boolean;
  onsave: (config: PrivacyFirewallConfig) => Promise<boolean>;
  pollIntervalMs?: number;
}

const DEFAULT_POLL_MS = 750;

/** Reactive state, polling, and actions for the NER section on the Privacy page. */
export function createNerState(deps: NerStateDeps) {
  let status = $state<NerStatusResponse | null>(null);
  let loading = $state(true);
  let actionBusy = $state(false);
  let error = $state('');
  let confirmDialogOpen = $state(false);
  let removeDialogOpen = $state(false);
  let personDraft = $state('0.5');
  let addressDraft = $state('0.3');
  let thresholdErrors = $state<NerThresholdErrors>({ person: '', address: '' });

  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let pollInFlight = false;
  let destroyed = false;

  let savedNer = $derived<PrivacyNerConfig>(clonePrivacyNer(deps.policy().ner));
  let isBusy = $derived(deps.busy() || actionBusy);
  let badge = $derived(
    nerStatusBadge(loading && !status ? 'loading' : (status?.state ?? 'unavailable'))
  );
  let confirmDetails = $derived(buildNerConfirmDetails(status, savedNer.idleUnloadMinutes));
  let progress = $derived(downloadProgress(status?.bytes, status?.total));
  let thresholdsDirty = $derived(thresholdsChanged(savedNer.thresholds, personDraft, addressDraft));

  $effect(() => {
    const ner = savedNer;
    personDraft = formatThresholdInput(ner.thresholds.person);
    addressDraft = formatThresholdInput(ner.thresholds.address);
    thresholdErrors = { person: '', address: '' };
  });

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
        error = '';
        syncPolling(res.data);
      } else {
        error = res.error;
        stopPolling();
      }
    } finally {
      pollInFlight = false;
    }
  }

  async function loadStatus(): Promise<void> {
    loading = true;
    error = '';
    const res = await fetchNerStatus();
    if (destroyed) return;
    loading = false;
    if (res.ok) {
      status = res.data;
      syncPolling(res.data);
    } else {
      error = res.error;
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

  async function runNerAction(
    call: () => Promise<ApiCallResult<NerStatusResponse>>
  ): Promise<boolean> {
    actionBusy = true;
    error = '';
    let res: ApiCallResult<NerStatusResponse>;
    try {
      res = await call();
    } finally {
      actionBusy = false;
    }
    if (destroyed) return false;
    if (!res.ok) {
      error = res.error;
      return false;
    }
    status = res.data;
    syncPolling(res.data);
    return true;
  }

  async function saveNerPolicy(next: PrivacyNerConfig): Promise<boolean> {
    return deps.onsave({ ...deps.policy(), ner: next });
  }

  function openConfirmDialog(): void {
    if (!isBusy) {
      error = '';
      confirmDialogOpen = true;
    }
  }

  function closeConfirmDialog(): void {
    if (!actionBusy) confirmDialogOpen = false;
  }

  async function confirmDownload(): Promise<void> {
    if (isBusy) return;
    const ok = await runNerAction(startNerDownload);
    confirmDialogOpen = false;
    if (ok && !savedNer.enabled) {
      await saveNerPolicy({ ...savedNer, enabled: true });
    }
  }

  async function retryDownload(): Promise<void> {
    if (!isBusy) await runNerAction(startNerDownload);
  }

  async function cancelDownload(): Promise<void> {
    if (!actionBusy) await runNerAction(deleteNerModel);
  }

  function openRemoveDialog(): void {
    if (!isBusy) {
      error = '';
      removeDialogOpen = true;
    }
  }

  function closeRemoveDialog(): void {
    if (!actionBusy) removeDialogOpen = false;
  }

  async function confirmRemove(): Promise<void> {
    if (isBusy) return;
    await runNerAction(deleteNerModel);
    removeDialogOpen = false;
  }

  async function toggleEnabled(checked: boolean): Promise<void> {
    if (isBusy) return;
    error = '';
    await saveNerPolicy({ ...savedNer, enabled: checked });
  }

  async function setIdleUnloadMinutes(minutes: number): Promise<void> {
    if (isBusy) return;
    error = '';
    await saveNerPolicy({ ...savedNer, idleUnloadMinutes: minutes });
  }

  async function setConcurrency(count: number): Promise<void> {
    if (isBusy) return;
    error = '';
    await saveNerPolicy({ ...savedNer, concurrency: count });
  }

  function setPersonDraft(value: string): void {
    personDraft = value;
    if (thresholdErrors.person) thresholdErrors = { ...thresholdErrors, person: '' };
  }

  function setAddressDraft(value: string): void {
    addressDraft = value;
    if (thresholdErrors.address) thresholdErrors = { ...thresholdErrors, address: '' };
  }

  async function saveThresholds(): Promise<void> {
    if (isBusy) return;
    error = '';
    const checked = validateNerThresholds(personDraft, addressDraft);
    thresholdErrors = checked.errors;
    if (checked.valid) {
      await saveNerPolicy({ ...savedNer, thresholds: checked.value });
    }
  }

  return {
    get status() { return status; },
    get loading() { return loading; },
    get actionBusy() { return actionBusy; },
    get isBusy() { return isBusy; },
    get error() { return error; },
    get savedNer() { return savedNer; },
    get badge() { return badge; },
    get confirmDialogOpen() { return confirmDialogOpen; },
    get removeDialogOpen() { return removeDialogOpen; },
    get confirmDetails() { return confirmDetails; },
    get progress() { return progress; },
    get personDraft() { return personDraft; },
    get addressDraft() { return addressDraft; },
    get thresholdErrors() { return thresholdErrors; },
    get thresholdsDirty() { return thresholdsDirty; },
    mount,
    loadStatus,
    openConfirmDialog,
    closeConfirmDialog,
    confirmDownload,
    retryDownload,
    cancelDownload,
    openRemoveDialog,
    closeRemoveDialog,
    confirmRemove,
    toggleEnabled,
    setPersonDraft,
    setAddressDraft,
    saveThresholds,
    setIdleUnloadMinutes,
    setConcurrency
  };
}
