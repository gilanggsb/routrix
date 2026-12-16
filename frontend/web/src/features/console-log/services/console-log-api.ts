import { apiRequest, type ApiCallResult } from '../../../lib/api-client.ts';
import { subscribeEventSource } from '../../../lib/event-source.ts';
import { API_ROUTES } from '../../../lib/routes.ts';
import {
  extractLogEntries,
  parseDroppedCount,
  parseLogFrame,
  type LogEntry
} from '../logic/console-log.ts';

export type { LogEntry };

export async function fetchConsoleLogs(): Promise<ApiCallResult<LogEntry[]>> {
  const res = await apiRequest<unknown>(API_ROUTES.consoleLogs);
  if (!res.ok) return res;
  return { ...res, data: extractLogEntries(res.data) };
}

export function clearConsoleLogs(): Promise<ApiCallResult<unknown>> {
  return apiRequest<unknown>(API_ROUTES.consoleLogs, { method: 'DELETE' });
}

export function subscribeConsoleLogs(handlers: {
  onEntries: (entries: LogEntry[]) => void;
  onDropped?: (count: number) => void;
  onOpen?: () => void;
  onError?: () => void;
}): () => void {
  return subscribeEventSource(API_ROUTES.consoleLogsStream, {
    onMessage: (data) => {
      const entries = parseLogFrame(data);
      if (entries.length > 0) handlers.onEntries(entries);
    },
    events: {
      dropped: (data) => {
        const count = parseDroppedCount(data);
        if (count > 0) handlers.onDropped?.(count);
      }
    },
    onOpen: handlers.onOpen,
    onError: handlers.onError
  });
}
