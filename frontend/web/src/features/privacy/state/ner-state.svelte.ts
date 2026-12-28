import { untrack } from 'svelte';
import {
  clonePrivacyNer,
  type PrivacyFirewallConfig,
  type PrivacyNerConfig,
  type PrivacyNerThresholds
} from '../../settings/logic/privacy-pure';
import {
  deleteNerModel,
  fetchNerStatus,
  startNerDownload
} from '../../settings/services/privacy-ner-api';
import {
  PRIVACY_WRITE_BLOCKED_NOTICE,
  type PrivacyWriteResult
} from '../../settings/logic/privacy-write-lock';
import type { ApiCallResult } from '../../../lib/api-client';
import {
  buildNerConfirmDetails,
  downloadProgress,
  nerDownloadLabel,
  isNerPollingState,
  nerStatusBadge,
  type NerStatusResponse
} from '../logic/ner-format';
import {
  formatThresholdInput,
  shouldResetThresholdDrafts,
  thresholdsChanged,
  validateNerThresholds,
  type NerThresholdErrors
} from '../logic/ner-thresholds';

export interface NerStateDeps {
  policy: () => PrivacyFirewallConfig;
  /** True only when the settings page runs a full-page action (import database, restart). */
  locked: () => boolean;
  /** True while any privacyFirewall write is pending (page-level lock). Survives NerSection remounts. */
  writeLocked?: () => boolean;
  /** Saves `update` applied to the fresh saved policy. Waits for other privacy writes first. */
  onsave: (
    update: (current: PrivacyFirewallConfig) => PrivacyFirewallConfig
  ) => Promise<PrivacyWriteResult>;
  pollIntervalMs?: number;
}

const DEFAULT_POLL_MS = 750;

/** Reactive state, polling, and actions for the NER section on the Privacy page. */
export function createNerState(deps: NerStateDeps) {
  let status = $state<NerStatusResponse | null>(null);
  let loading = $state(true);
  // Names of running NER actions. All of them share the one key `ner` and lock only each other.
  let running = $state<string[]>([]);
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
  let actionBusy = $derived(running.length > 0);
  let isBusy = $derived(deps.locked() || actionBusy);
  // Actions that PATCH privacyFirewall also wait for every other privacy write.
  let isWriteBusy = $derived(isBusy || (deps.writeLocked?.() ?? false));
  let badge = $derived(
    nerStatusBadge(loading && !status ? 'loading' : (status?.state ?? 'unavailable'))
  );
  let confirmDetails = $derived(buildNerConfirmDetails(status, savedNer.idleUnloadMinutes));
  let progress = $derived(downloadProgress(status?.bytes, status?.total));
  let downloadLabel = $derived(nerDownloadLabel(status));
  let thresholdsDirty = $derived(thresholdsChanged(savedNer.thresholds, personDraft, addressDraft));

  // Last saved thresholds seen by the effect. Not reactive on purpose.
  let seenThresholds: PrivacyNerThresholds | null = null;

  $effect(() => {
    const { person, address } = savedNer.thresholds;
    untrack(() => {
      const next = { person, address };
      // An unrelated reload must not wipe an unsaved edit. A save of the draft itself
      // makes the draft equal to the saved values, so it is not dirty and resets cleanly.
      const reset = shouldResetThresholdDrafts(
        seenThresholds,
        next,
        thresholdsChanged(seenThresholds ?? next, personDraft, addressDraft)
      );
      seenThresholds = next;
      if (!reset) return;
      personDraft = formatThresholdInput(person);
      addressDraft = formatThresholdInput(address);
      thresholdErrors = { person: '', address: '' };
    });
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

  function isRunning(name: string): boolean {
    return running.includes(name);
  }

  /** Run one NER action under the shared `ner` lock. The name always clears, even on throw. */
  async function track<T>(name: string, run: () => Promise<T>): Promise<T> {
    running.push(name);
    try {
      return await run();
    } finally {
      const index = running.indexOf(name);
      if (index >= 0) running.splice(index, 1);
    }
  }

  async function runNerAction(
    call: () => Promise<ApiCallResult<NerStatusResponse>>
  ): Promise<boolean> {
    error = '';
    const res = await call();
    if (destroyed) return false;
    if (!res.ok) {
      error = res.error;
      return false;
    }
    status = res.data;
    syncPolling(res.data);
    return true;
  }

  /** Save a NER patch on top of the freshest saved policy. A write that never ran shows an error. */
  async function saveNerPolicy(patch: Partial<PrivacyNerConfig>): Promise<boolean> {
    const result = await deps.onsave((current) => ({
      ...current,
      ner: { ...clonePrivacyNer(current.ner), ...patch }
    }));
    if (result === 'blocked' && !destroyed) {
      error = `The NER setting was not saved. ${PRIVACY_WRITE_BLOCKED_NOTICE}`;
    }
    return result === 'saved';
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
    if (isWriteBusy) return;
    await track('download', async () => {
      const ok = await runNerAction(startNerDownload);
      confirmDialogOpen = false;
      if (ok && !savedNer.enabled) {
        await saveNerPolicy({ enabled: true });
      }
    });
  }

  async function retryDownload(): Promise<void> {
    if (!isBusy) await track('retry', () => runNerAction(startNerDownload));
  }

  async function cancelDownload(): Promise<void> {
    if (!isBusy) await track('cancel', () => runNerAction(deleteNerModel));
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
    await track('remove', async () => {
      await runNerAction(deleteNerModel);
      removeDialogOpen = false;
    });
  }

  async function toggleEnabled(checked: boolean): Promise<void> {
    if (isWriteBusy) return;
    error = '';
    await track('toggle', () => saveNerPolicy({ enabled: checked }));
  }

  async function setIdleUnloadMinutes(minutes: number): Promise<void> {
    if (isWriteBusy) return;
    error = '';
    await track('idle', () => saveNerPolicy({ idleUnloadMinutes: minutes }));
  }

  async function setConcurrency(count: number): Promise<void> {
    if (isWriteBusy) return;
    error = '';
    await track('concurrency', () => saveNerPolicy({ concurrency: count }));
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
    if (isWriteBusy) return;
    error = '';
    const checked = validateNerThresholds(personDraft, addressDraft);
    thresholdErrors = checked.errors;
    if (checked.valid) {
      await track('thresholds', () => saveNerPolicy({ thresholds: checked.value }));
    }
  }

  return {
    get status() { return status; },
    get loading() { return loading; },
    get actionBusy() { return actionBusy; },
    get isBusy() { return isBusy; },
    get isWriteBusy() { return isWriteBusy; },
    get error() { return error; },
    get savedNer() { return savedNer; },
    get badge() { return badge; },
    get confirmDialogOpen() { return confirmDialogOpen; },
    get removeDialogOpen() { return removeDialogOpen; },
    get confirmDetails() { return confirmDetails; },
    get progress() { return progress; },
    get downloadLabel() { return downloadLabel; },
    isRunning,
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
