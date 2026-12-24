import { formatApiError } from '../../../lib/api-client';
import { createActionState, runApiAction } from '../../dashboard/logic/action-runner';
import {
  addDropped,
  API_KEY_FILTER_ALL,
  API_KEY_FILTER_NONE,
  collectApiKeyNames,
  emptyLogBuffer,
  filterEntries,
  ingestEntries,
  resumeBuffer,
  type LevelFilter,
  type LogBuffer,
  type LogEntry
} from '../logic/console-log';
import {
  dismissConsoleError,
  pickConsoleError,
  type ActiveConsoleError
} from '../logic/console-log-view';
import { clearConsoleLogs, fetchConsoleLogs, subscribeConsoleLogs } from '../services/console-log-api';

export const LEVEL_FILTER_OPTIONS: Array<{ value: LevelFilter; label: string }> = [
  { value: 'all', label: 'All' },
  { value: 'info', label: 'Info' },
  { value: 'warn', label: 'Warn' },
  { value: 'error', label: 'Error' }
];

/** Reactive state and live SSE subscription for the console log page. */
export class ConsoleLogState {
  buffer = $state<LogBuffer>(emptyLogBuffer());
  level = $state<LevelFilter>('all');
  apiKey = $state<string>(API_KEY_FILTER_ALL);
  search = $state('');
  requestId = $state('');
  paused = $state(false);
  connection = $state<'connecting' | 'connected' | 'reconnecting'>('connecting');
  loadError = $state('');
  ui = $state(createActionState());
  activeError = $derived<ActiveConsoleError | null>(
    pickConsoleError(this.loadError, this.ui.errorMsg)
  );

  entries = $derived(this.buffer.entries);
  pendingCount = $derived(this.buffer.pending.length);
  dropped = $derived(this.buffer.dropped);
  apiKeyNames = $derived<string[]>(collectApiKeyNames(this.buffer.entries));
  isMissingApiKeyFilter = $derived<boolean>(
    this.apiKey !== API_KEY_FILTER_ALL &&
      this.apiKey !== API_KEY_FILTER_NONE &&
      !this.apiKeyNames.includes(this.apiKey)
  );
  visibleEntries = $derived<LogEntry[]>(
    filterEntries(this.buffer.entries, {
      level: this.level,
      apiKey: this.apiKey,
      search: this.search,
      requestId: this.requestId
    })
  );

  mount = (): (() => void) => {
    void this.refresh();
    return subscribeConsoleLogs({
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

  clear = async (): Promise<void> => {
    await runApiAction(this.ui, () => clearConsoleLogs(), {
      successNotice: 'Console log cleared.',
      onSuccess: () => {
        this.buffer = emptyLogBuffer();
      }
    });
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
