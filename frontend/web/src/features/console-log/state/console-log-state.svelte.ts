import { formatApiError } from '../../../lib/api-client';
import { createActionState, runApiAction } from '../../dashboard/logic/action-runner';
import {
  addDropped,
  emptyLogBuffer,
  filterEntries,
  ingestEntries,
  resumeBuffer,
  type LogBuffer,
  type LogEntry
} from '../logic/console-log';
import {
  buildHistogram,
  HISTOGRAM_BUCKETS,
  HISTOGRAM_WINDOW_MS,
  dismissConsoleError,
  filterGroups,
  groupRequests,
  pickConsoleError,
  systemEntries,
  type ActiveConsoleError,
  type QueryToken,
  type RequestGroup
} from '../logic/console-log-view';
import { requestSheet, systemSheet, type SheetModel } from '../logic/console-log-sheet';
import {
  buildQuery,
  commitQueryInput,
  countPendingRequests,
  levelFromQuery
} from '../logic/console-log-page';
import { clearConsoleLogs, fetchConsoleLogs, subscribeConsoleLogs } from '../services/console-log-api';

export type ConsoleLogTab = 'requests' | 'system';

/** Reactive state and live SSE subscription for the console log page. */
export class ConsoleLogState {
  buffer = $state<LogBuffer>(emptyLogBuffer());
  tab = $state<ConsoleLogTab>('requests');
  /** Finished `key:value` filters shown as chips. */
  chips = $state<QueryToken[]>([]);
  /** Text still being typed in the search bar. */
  input = $state('');
  selectedRequestId = $state<string | null>(null);
  selectedSystemSeq = $state<number | null>(null);
  confirmingClear = $state(false);
  paused = $state(false);
  /** Clock for the histogram window; ticks once per bucket so bars slide while idle. */
  now = $state(Date.now());
  connection = $state<'connecting' | 'connected' | 'reconnecting'>('connecting');
  loadError = $state('');
  ui = $state(createActionState());
  activeError = $derived<ActiveConsoleError | null>(
    pickConsoleError(this.loadError, this.ui.errorMsg)
  );

  entries = $derived(this.buffer.entries);
  dropped = $derived(this.buffer.dropped);
  pendingRequestCount = $derived(countPendingRequests(this.buffer.entries, this.buffer.pending));
  query = $derived(buildQuery(this.chips, this.input));
  groups = $derived<RequestGroup[]>(groupRequests(this.buffer.entries));
  requests = $derived<RequestGroup[]>(filterGroups(this.groups, this.query));
  systemLines = $derived<LogEntry[]>(
    filterEntries(systemEntries(this.buffer.entries), {
      level: levelFromQuery(this.query),
      apiKey: '',
      search: this.query.free,
      requestId: ''
    })
  );
  histogram = $derived(buildHistogram(this.buffer.entries, this.now));
  /** Lines behind the visible rows of the active tab, oldest first. */
  visibleLines = $derived<LogEntry[]>(
    this.tab === 'requests'
      ? this.requests.flatMap((group) => group.lines).sort((a, b) => a.seq - b.seq)
      : [...this.systemLines].sort((a, b) => a.seq - b.seq)
  );
  /** Sheet of the selected request or system line; null when none or evicted from the buffer. */
  sheet = $derived<SheetModel | null>(this.buildSheet());

  mount = (): (() => void) => {
    void this.refresh();
    const clock = setInterval(() => {
      this.now = Date.now();
    }, HISTOGRAM_WINDOW_MS / HISTOGRAM_BUCKETS);
    const unsubscribe = subscribeConsoleLogs({
      onEntries: (rows) => this.ingest(rows),
      onDropped: (count) => {
        this.buffer = addDropped(this.buffer, count);
      },
      onOpen: () => {
        this.connection = 'connected';
      },
      onError: () => {
        this.connection = 'reconnecting';
      }
    });
    return () => {
      clearInterval(clock);
      unsubscribe();
    };
  };

  refresh = async (): Promise<void> => {
    const res = await fetchConsoleLogs();
    if (!res.ok) {
      this.loadError = `Console logs: ${formatApiError(res)}`;
      return;
    }
    this.loadError = '';
    this.ingest(res.data);
  };

  ingest = (rows: LogEntry[]): void => {
    this.buffer = ingestEntries(this.buffer, rows, this.paused);
  };

  pause = (): void => {
    this.paused = true;
  };

  resume = (): void => {
    this.paused = false;
    this.buffer = resumeBuffer(this.buffer);
  };

  togglePause = (): void => {
    if (this.paused) this.resume();
    else this.pause();
  };

  commitInput = (force = false): void => {
    const { tokens, rest } = commitQueryInput(this.input, force);
    if (tokens.length > 0) this.chips = [...this.chips, ...tokens];
    this.input = rest;
  };

  removeChip = (index: number): void => {
    this.chips = this.chips.filter((_, i) => i !== index);
  };

  private buildSheet(): SheetModel | null {
    const group = this.groups.find((g) => g.id === this.selectedRequestId);
    if (group) return requestSheet(group);
    const line = this.buffer.entries.find((e) => e.seq === this.selectedSystemSeq);
    return line && !line.request_id ? systemSheet(line) : null;
  }

  selectRequest = (id: string | null): void => {
    this.selectedRequestId = id;
    this.selectedSystemSeq = null;
  };

  selectSystem = (seq: number): void => {
    this.selectedSystemSeq = seq;
    this.selectedRequestId = null;
  };

  showTab = (tab: ConsoleLogTab): void => {
    this.tab = tab;
    this.selectRequest(null);
  };

  /** Add a `key:` chip for the API key unless it is already filtered. */
  filterByKey = (name: string): void => {
    if (this.chips.some((c) => c.key === 'key' && c.value === name)) return;
    this.chips = [...this.chips, { key: 'key', value: name }];
  };

  requestClear = (): void => {
    this.confirmingClear = true;
  };

  cancelClear = (): void => {
    if (!this.ui.busy) this.confirmingClear = false;
  };

  clear = async (): Promise<void> => {
    await runApiAction(this.ui, () => clearConsoleLogs(), {
      successNotice: 'Console log cleared.',
      onSuccess: () => {
        this.buffer = emptyLogBuffer();
        this.selectRequest(null);
      }
    });
    this.confirmingClear = false;
  };

  dismissDropped = (): void => {
    this.buffer = { ...this.buffer, dropped: 0 };
  };

  dismissError = (target: ActiveConsoleError | null): void => {
    const next = dismissConsoleError(
      { loadError: this.loadError, actionError: this.ui.errorMsg },
      target
    );
    this.loadError = next.loadError;
    this.ui.errorMsg = next.actionError;
  };
}
