import { formatApiError } from '../../../lib/api-client';
import {
  autoMapClaimPreview,
  type CustomModelItem,
  type LibraryModel,
  type ModelComboOption,
  type ProbeHistoryFilters,
  type ProbeHistoryPage,
  type ProbeMode,
  type ProbeProtocol,
  type ProbeRunRecord,
  type ProbeRunSnapshot,
  type ProbeSampleDetail,
  type ProviderGroupOption,
  type SampleProgress
} from '../logic/probe-pure';
import {
  cancelProbeRun,
  clearProbeHistory,
  fetchCustomModels,
  fetchProbeHistory,
  fetchProbeLibrary,
  fetchProbeTargets,
  getProbeRun,
  getProbeSampleDetail,
  startProbeRun,
  type StartProbePayload
} from '../services/probe-api';

const SAMPLE_POLL_MS = 600;
// Retries wait 0.6, 1.2, 2.4 and 4.8 s. The first fetch can fail before the round starts.
const SAMPLE_MAX_FAILURES = 5;

export class ProbeState {
  loading = $state(true);
  featureEnabled = $state(true);
  mode = $state<ProbeMode>('provider');

  providerGroups = $state<ProviderGroupOption[]>([]);
  modelCombos = $state<ModelComboOption[]>([]);
  libraryModels = $state<LibraryModel[]>([]);
  libraryReady = $state(false);

  selectedProviderGroupId = $state('');
  selectedConnectionId = $state('');
  selectedProviderModel = $state('');
  selectedGatewayModel = $state('');

  // Custom mode (API key kept strictly in memory)
  customBaseUrl = $state('');
  customApiKey = $state('');
  customModels = $state<CustomModelItem[]>([]);
  selectedCustomModel = $state('');
  fetchingCustomModels = $state(false);
  customModelsError = $state('');

  protocol = $state<ProbeProtocol>('chat_completions');
  claimOverride = $state('');
  manualClaimOpen = $state(false);

  activeRun = $state<ProbeRunSnapshot | null>(null);
  starting = $state(false);
  cancelling = $state(false);
  errorMsg = $state('');
  conflictRunId = $state('');

  // Sample detail drawer state (kept in ProbeState so it survives running card unmount)
  sampleDrawerOpen = $state(false);
  sampleDrawerRunId = $state<string | null>(null);
  sampleDrawerIndex = $state<number | null>(null);
  sampleDetail = $state<ProbeSampleDetail | null>(null);
  sampleDetailLoading = $state(false);
  sampleDetailError = $state('');
  sampleLastProgress = $state<SampleProgress | null>(null);

  // History state
  historyPage = $state<ProbeHistoryPage | null>(null);
  historyLoading = $state(false);
  historyError = $state('');
  historyPageNum = $state(1);
  historyFilters = $state<ProbeHistoryFilters>({
    search: '',
    mode: '',
    protocol: '',
    verdict: '',
    timeRange: 'all'
  });
  selectedHistoryRun = $state<ProbeRunRecord | null>(null);
  clearModalOpen = $state(false);
  clearingHistory = $state(false);

  private pollTimer: ReturnType<typeof setTimeout> | null = null;
  private samplePollTimer: ReturnType<typeof setTimeout> | null = null;
  private lastRequest = $state<StartProbePayload | null>(null);
  private runGeneration = 0;
  private sampleGeneration = 0;
  private sampleInFlight = false;
  private sampleFailures = 0;
  private historyRequestId = 0;
  private historyClearId = 0;
  private destroyed = false;

  selectedProviderGroup = $derived(
    this.providerGroups.find((g) => g.id === this.selectedProviderGroupId) ?? null
  );

  selectedConnection = $derived(
    this.selectedProviderGroup?.connections.find((c) => c.id === this.selectedConnectionId) ?? null
  );

  availableProviderModels = $derived(
    this.selectedConnection?.models.length
      ? this.selectedConnection.models
      : (this.selectedProviderGroup?.models ?? [])
  );

  activeTargetModel = $derived.by(() => {
    if (this.mode === 'provider') return this.selectedProviderModel;
    if (this.mode === 'model') return this.selectedGatewayModel;
    return this.selectedCustomModel;
  });

  expectedIdentity = $derived.by(() => {
    if (this.claimOverride.trim()) {
      return (
        this.libraryModels.find((m) => m.id === this.claimOverride.trim()) ?? {
          id: this.claimOverride.trim(),
          displayName: this.claimOverride.trim(),
          family: '',
          familyName: ''
        }
      );
    }
    return autoMapClaimPreview(this.activeTargetModel, this.libraryModels);
  });

  private isRunInFlight(run: ProbeRunSnapshot | null): boolean {
    if (!run) return false;
    return (
      run.status === 'preparing' ||
      run.status === 'running' ||
      (run.status === 'cancelled' && run.verdict === null)
    );
  }

  sampleRunFinished = $derived(
    this.activeRun !== null &&
      this.sampleDrawerRunId === this.activeRun.id &&
      !this.isRunInFlight(this.activeRun)
  );

  activeSampleProgress = $derived.by(() => {
    if (this.sampleDrawerIndex === null) return null;
    if (this.activeRun && this.activeRun.id === this.sampleDrawerRunId) {
      const live = this.activeRun.samples.find((s) => s.index === this.sampleDrawerIndex);
      if (live) return live;
    }
    return this.sampleLastProgress;
  });

  canStart = $derived.by(() => {
    if (!this.featureEnabled || this.starting) return false;
    if (this.isRunInFlight(this.activeRun)) {
      return false;
    }
    if (this.mode === 'provider') {
      return Boolean(this.selectedConnectionId && this.selectedProviderModel);
    }
    if (this.mode === 'model') {
      return Boolean(this.selectedGatewayModel);
    }
    return Boolean(this.customBaseUrl.trim() && this.customApiKey.trim() && this.selectedCustomModel);
  });

  canRerun = $derived.by(() => {
    if (!this.featureEnabled || this.starting || !this.lastRequest) return false;
    if (this.isRunInFlight(this.activeRun)) {
      return false;
    }
    return true;
  });

  mount(): () => void {
    this.destroyed = false;
    void this.loadInitial();
    return () => {
      this.destroyed = true;
      this.runGeneration += 1;
      this.stopPolling();
      this.closeSampleDrawer();
      this.lastRequest = null;
    };
  }

  async loadInitial(): Promise<void> {
    this.loading = true;
    this.errorMsg = '';
    const [libRes, targets] = await Promise.all([fetchProbeLibrary(), fetchProbeTargets()]);
    this.loading = false;

    if (!libRes.ok && libRes.status === 404) {
      this.featureEnabled = false;
      return;
    }
    this.featureEnabled = true;
    if (libRes.ok) {
      this.libraryReady = libRes.data.ready;
      this.libraryModels = libRes.data.models ?? [];
    }

    this.providerGroups = targets.providerGroups;
    this.modelCombos = targets.modelCombos;

    if (!this.selectedProviderGroupId && this.providerGroups.length > 0) {
      const preferred =
        this.providerGroups.find((g) => g.models.length > 0) ?? this.providerGroups[0];
      this.selectProviderGroup(preferred.id);
    }
    if (!this.selectedGatewayModel && this.modelCombos.length > 0) {
      this.selectedGatewayModel = this.modelCombos[0].value;
    }
  }

  setMode(next: ProbeMode): void {
    this.mode = next;
    this.claimOverride = '';
    this.manualClaimOpen = false;
    this.errorMsg = '';
  }

  selectProviderGroup(groupId: string): void {
    this.selectedProviderGroupId = groupId;
    const group = this.providerGroups.find((g) => g.id === groupId);
    const conn =
      group?.connections.find((c) => c.isActive && c.models.length > 0) ??
      group?.connections.find((c) => c.isActive) ??
      group?.connections[0];
    this.selectedConnectionId = conn?.id ?? '';
    const models = conn?.models.length ? conn.models : (group?.models ?? []);
    this.selectedProviderModel = models[0] ?? '';
    this.claimOverride = '';
  }

  selectConnection(connId: string): void {
    this.selectedConnectionId = connId;
    const conn = this.selectedProviderGroup?.connections.find((c) => c.id === connId);
    const models = conn?.models.length ? conn.models : (this.selectedProviderGroup?.models ?? []);
    if (!models.includes(this.selectedProviderModel)) {
      this.selectedProviderModel = models[0] ?? '';
    }
    this.claimOverride = '';
  }

  async loadCustomModels(): Promise<void> {
    this.customModelsError = '';
    this.fetchingCustomModels = true;
    const res = await fetchCustomModels(this.customBaseUrl.trim(), this.customApiKey.trim());
    this.fetchingCustomModels = false;
    if (!res.ok) {
      this.customModels = [];
      this.selectedCustomModel = '';
      this.customModelsError = formatApiError(res);
      return;
    }
    this.customModels = res.data.models;
    this.selectedCustomModel = this.customModels[0]?.id ?? '';
    this.claimOverride = '';
  }

  async startProbe(): Promise<void> {
    if (!this.canStart) return;
    await this.executeProbeRequest({
      mode: this.mode,
      providerId: this.mode === 'provider' ? this.selectedConnectionId : undefined,
      model: this.activeTargetModel,
      protocol: this.protocol,
      claim: this.claimOverride.trim() || undefined,
      baseUrl: this.mode === 'custom' ? this.customBaseUrl.trim() : undefined,
      apiKey: this.mode === 'custom' ? this.customApiKey.trim() : undefined
    });
  }

  async rerun(): Promise<void> {
    if (!this.canRerun || !this.lastRequest) return;
    await this.executeProbeRequest(this.lastRequest);
  }

  private async executeProbeRequest(payload: StartProbePayload): Promise<boolean> {
    const gen = this.runGeneration;
    this.closeSampleDrawer();
    this.errorMsg = '';
    this.conflictRunId = '';
    this.starting = true;

    const res = await startProbeRun(payload);
    if (this.destroyed || gen !== this.runGeneration) return false;

    if (!res.ok) {
      this.starting = false;
      if (res.status === 404) {
        this.featureEnabled = false;
        return false;
      }
      if (res.status === 409) {
        const body = 'data' in res ? (res.data as { activeRunId?: string } | undefined) : undefined;
        this.conflictRunId = body?.activeRunId ?? '';
        this.errorMsg = 'Another probe is already running.';
        return false;
      }
      this.errorMsg = formatApiError(res);
      return false;
    }

    this.lastRequest = payload;
    await this.watchRunInternal(res.data.id, gen);
    if (!this.destroyed && gen === this.runGeneration) {
      this.starting = false;
    }
    return true;
  }

  resetRun(): void {
    this.runGeneration += 1;
    this.stopPolling();
    this.closeSampleDrawer();
    this.activeRun = null;
    this.lastRequest = null;
    this.errorMsg = '';
    this.conflictRunId = '';
    this.starting = false;
    this.cancelling = false;
  }

  async watchRun(id: string): Promise<void> {
    const gen = ++this.runGeneration;
    this.closeSampleDrawer();
    this.lastRequest = null;
    await this.watchRunInternal(id, gen);
  }

  private syncSampleLastProgress(run: ProbeRunSnapshot): void {
    if (!this.sampleDrawerOpen || this.sampleDrawerRunId !== run.id || this.sampleDrawerIndex === null) {
      return;
    }
    const sample = run.samples.find((s) => s.index === this.sampleDrawerIndex);
    if (sample) {
      this.sampleLastProgress = sample;
    }
  }

  private async watchRunInternal(id: string, gen: number): Promise<void> {
    this.stopPolling();
    const res = await getProbeRun(id);
    if (this.destroyed || gen !== this.runGeneration) return;
    if (!res.ok) {
      this.errorMsg = formatApiError(res);
      return;
    }
    this.activeRun = res.data;
    this.syncSampleLastProgress(res.data);
    if (this.isRunInFlight(res.data)) {
      this.schedulePoll(id, gen);
    } else if (res.data.status === 'completed') {
      void this.loadLibraryIfNeeded();
    }
  }

  private async loadLibraryIfNeeded(): Promise<void> {
    if (this.libraryReady) return;
    const libRes = await fetchProbeLibrary();
    if (libRes.ok && libRes.data.ready) {
      this.libraryReady = true;
      this.libraryModels = libRes.data.models ?? [];
    }
  }

  private schedulePoll(id: string, gen: number): void {
    this.pollTimer = setTimeout(async () => {
      if (this.destroyed || gen !== this.runGeneration) return;
      const res = await getProbeRun(id);
      if (this.destroyed || gen !== this.runGeneration) return;
      if (res.ok) {
        this.activeRun = res.data;
        this.syncSampleLastProgress(res.data);
        if (this.isRunInFlight(res.data)) {
          this.schedulePoll(id, gen);
        } else if (res.data.status === 'completed') {
          void this.loadLibraryIfNeeded();
        }
      }
    }, 600);
  }

  private stopPolling(): void {
    if (this.pollTimer !== null) {
      clearTimeout(this.pollTimer);
      this.pollTimer = null;
    }
  }

  openSampleDrawer(index: number): void {
    if (!this.activeRun) return;
    const runId = this.activeRun.id;
    this.sampleGeneration += 1;
    this.stopSamplePolling();
    this.sampleInFlight = false;
    this.sampleFailures = 0;
    this.sampleDrawerOpen = true;
    this.sampleDrawerRunId = runId;
    this.sampleDrawerIndex = index;
    this.sampleDetail = null;
    this.sampleDetailError = '';
    this.sampleDetailLoading = true;
    this.sampleLastProgress = this.activeRun.samples.find((s) => s.index === index) ?? null;
    void this.fetchSampleDetailOnce(runId, index, this.sampleGeneration);
  }

  closeSampleDrawer(): void {
    this.sampleDrawerOpen = false;
    this.sampleGeneration += 1;
    this.stopSamplePolling();
    this.sampleInFlight = false;
    this.sampleDetailLoading = false;
    this.sampleDetailError = '';
  }

  private async fetchSampleDetailOnce(runId: string, index: number, gen: number): Promise<void> {
    if (this.destroyed || !this.sampleDrawerOpen || gen !== this.sampleGeneration) return;
    if (this.sampleDrawerRunId !== runId || this.sampleDrawerIndex !== index) return;
    if (this.sampleInFlight) return;

    const wasFinishedAtStart =
      this.activeRun?.id === runId && !this.isRunInFlight(this.activeRun);

    this.sampleInFlight = true;
    let res: Awaited<ReturnType<typeof getProbeSampleDetail>>;
    try {
      res = await getProbeSampleDetail(runId, index);
    } finally {
      this.sampleInFlight = false;
    }

    if (this.destroyed || !this.sampleDrawerOpen || gen !== this.sampleGeneration) return;
    if (this.sampleDrawerRunId !== runId || this.sampleDrawerIndex !== index) return;

    if (res.ok) {
      this.sampleDetail = res.data;
      this.sampleDetailError = '';
      this.sampleDetailLoading = false;
      this.sampleFailures = 0;
    } else {
      this.sampleFailures += 1;
      this.sampleDetailLoading = false;
      const message = formatApiError(res);
      if (res.status === 401 || this.sampleFailures >= SAMPLE_MAX_FAILURES) {
        this.sampleDetailError = `${message.replace(/\.$/, '')}. Close this panel and open the question to try again.`;
        return;
      }
      this.sampleDetailError = message;
    }

    const isFinishedNow =
      this.activeRun?.id === runId && !this.isRunInFlight(this.activeRun);
    if (isFinishedNow && wasFinishedAtStart && (res.ok || res.status === 404)) {
      return;
    }

    this.scheduleSamplePoll(runId, index, gen);
  }

  private scheduleSamplePoll(runId: string, index: number, gen: number): void {
    this.stopSamplePolling();
    if (this.destroyed || !this.sampleDrawerOpen || gen !== this.sampleGeneration) return;
    const delay = SAMPLE_POLL_MS * 2 ** Math.max(0, this.sampleFailures - 1);
    this.samplePollTimer = setTimeout(() => {
      this.samplePollTimer = null;
      void this.fetchSampleDetailOnce(runId, index, gen);
    }, delay);
  }

  private stopSamplePolling(): void {
    if (this.samplePollTimer !== null) {
      clearTimeout(this.samplePollTimer);
      this.samplePollTimer = null;
    }
  }

  async cancelActiveRun(): Promise<void> {
    if (!this.activeRun) return;
    const gen = this.runGeneration;
    this.cancelling = true;
    const id = this.activeRun.id;
    const res = await cancelProbeRun(id);
    if (this.destroyed || gen !== this.runGeneration) return;
    this.cancelling = false;
    if (res.ok) {
      this.stopPolling();
      await this.watchRunInternal(id, gen);
    }
  }

  async loadHistory(resetPage = false): Promise<void> {
    if (resetPage) this.historyPageNum = 1;
    const requestId = ++this.historyRequestId;
    this.historyLoading = true;
    this.historyError = '';
    this.historyPage = null;
    try {
      const res = await fetchProbeHistory(this.historyFilters, this.historyPageNum);
      if (requestId !== this.historyRequestId) return;
      if (!res.ok) {
        if (res.status === 404) {
          this.featureEnabled = false;
          return;
        }
        this.historyError = formatApiError(res);
        return;
      }
      this.historyPage = res.data;
    } catch {
      if (requestId === this.historyRequestId) {
        this.historyError = 'Unable to load probe history. Please try again.';
      }
    } finally {
      if (requestId === this.historyRequestId) this.historyLoading = false;
    }
  }

  async confirmClearHistory(): Promise<void> {
    const clearId = ++this.historyClearId;
    ++this.historyRequestId;
    this.historyLoading = false;
    this.historyPage = null;
    this.historyError = '';
    this.clearingHistory = true;
    try {
      const res = await clearProbeHistory();
      if (clearId !== this.historyClearId) return;
      if (!res.ok) {
        this.historyError = formatApiError(res);
        return;
      }
      this.clearModalOpen = false;
      this.selectedHistoryRun = null;
      ++this.historyRequestId;
      await this.loadHistory(true);
    } catch {
      if (clearId === this.historyClearId) {
        this.historyPage = null;
        this.historyError = 'Unable to clear probe history. Please try again.';
      }
    } finally {
      if (clearId === this.historyClearId) this.clearingHistory = false;
    }
  }
}
