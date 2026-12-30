import { confirmSessionDenied, type AuthResult } from '../../auth/services/auth-api.ts';
import { API_ROUTES, APP_ROUTES } from '../../../lib/routes.ts';
import type { MonitoringSnapshot, StreamStatus } from '../logic/types.ts';

interface Source { onmessage: ((event: MessageEvent) => void) | null; onerror: ((event: Event) => void) | null; close: () => void }
export interface MonitoringStreamOptions {
  createSource?: (url: string) => Source;
  prefersReducedMotion?: () => boolean;
  checkSession?: () => Promise<AuthResult>;
  onRedirect?: (url: string) => void;
  schedule?: (run: () => void, delay: number) => () => void;
}
export interface MonitoringStreamView { snapshot: MonitoringSnapshot | null; status: StreamStatus; error: string | null }
export interface MonitoringStream {
  pause: () => void; resume: () => void; reconnect: () => void; dispose: () => void;
}
const defaultSource = (url: string): Source => new EventSource(url);
const defaultSchedule = (run: () => void, delay: number) => {
  const timer = setTimeout(run, delay);
  return () => clearTimeout(timer);
};
function isSnapshot(value: unknown): value is MonitoringSnapshot {
  return typeof value === 'object' && value !== null && Array.isArray((value as MonitoringSnapshot).activeRequests) &&
    (value as MonitoringSnapshot).activeRequests.every((row) => typeof row === 'object' && row !== null) &&
    Array.isArray((value as MonitoringSnapshot).recentRequests) &&
    (value as MonitoringSnapshot).recentRequests.every((row) => typeof row === 'object' && row !== null) &&
    Array.isArray((value as MonitoringSnapshot).windowBuckets) &&
    typeof (value as MonitoringSnapshot).serverTimeMs === 'number';
}

export function createMonitoringStream(onChange: (view: MonitoringStreamView) => void, options: MonitoringStreamOptions = {}): MonitoringStream {
  const sourceFactory = options.createSource ?? defaultSource;
  const schedule = options.schedule ?? defaultSchedule;
  let source: Source | null = null;
  let cancelReconnect: (() => void) | null = null;
  let snapshot: MonitoringSnapshot | null = null;
  let status: StreamStatus = options.prefersReducedMotion?.() === true ? 'paused' : 'connecting';
  let error: string | null = null;
  let disposed = false;
  let paused = status === 'paused';
  let retry = 0;
  let attemptId = 0;
  const emit = () => onChange({ snapshot, status, error });
  const closeSource = () => {
    if (source === null) return;
    source.onmessage = null;
    source.onerror = null;
    source.close();
    source = null;
  };
  const connect = () => {
    if (disposed || paused) return;
    closeSource();
    attemptId += 1;
    const currentAttempt = attemptId;
    status = retry ? 'reconnecting' : 'connecting';
    emit();
    source = sourceFactory(API_ROUTES.monitoringStream);
    source.onmessage = (event) => {
      try {
        const parsed: unknown = JSON.parse(event.data);
        if (!isSnapshot(parsed)) throw new Error('Invalid monitoring snapshot');
        snapshot = parsed;
        retry = 0;
        status = 'connected';
        error = null;
        emit();
      } catch {
        error = 'Monitoring stream returned invalid data.';
        emit();
      }
    };
    source.onerror = () => {
      closeSource();
      if (disposed || paused || currentAttempt !== attemptId) return;
      error = 'Monitoring stream disconnected.';
      void handleAuthOrReconnect(currentAttempt);
    };
  };
  const handleAuthOrReconnect = async (expectedAttempt: number) => {
    if (disposed || paused || expectedAttempt !== attemptId) return;
    const auth = options.checkSession ? await options.checkSession() : null;
    if (disposed || paused || expectedAttempt !== attemptId) return;
    if (auth === 'denied') {
      status = 'denied';
      await confirmSessionDenied(options.checkSession, options.onRedirect, APP_ROUTES.login);
      if (disposed || expectedAttempt !== attemptId) return;
      emit();
      return;
    }
    status = 'reconnecting';
    const delay = Math.min(30_000, 1_000 * 2 ** retry);
    retry += 1;
    emit();
    cancelReconnect?.();
    cancelReconnect = schedule(() => { cancelReconnect = null; connect(); }, delay);
  };
  if (!paused) connect(); else emit();
  return {
    pause: () => { if (disposed) return; paused = true; attemptId += 1; cancelReconnect?.(); cancelReconnect = null; closeSource(); status = 'paused'; emit(); },
    resume: () => { if (disposed || !paused) return; paused = false; connect(); },
    reconnect: () => { if (disposed) return; paused = false; retry = 0; error = null; attemptId += 1; cancelReconnect?.(); cancelReconnect = null; connect(); },
    dispose: () => { disposed = true; attemptId += 1; cancelReconnect?.(); cancelReconnect = null; closeSource(); }
  };
}
