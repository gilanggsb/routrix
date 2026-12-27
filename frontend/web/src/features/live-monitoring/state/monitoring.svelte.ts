import type { MonitoringSnapshot, StreamStatus } from '../logic/types.ts';
import { getSession } from '../../auth/services/auth-api.ts';
import { createMonitoringStream, type MonitoringStream } from '../services/monitoring-stream.ts';

export class MonitoringState {
  snapshot = $state<MonitoringSnapshot | null>(null);
  status = $state<StreamStatus>('connecting');
  error = $state<string | null>(null);
  private stream: MonitoringStream | null = null;
  private removeVisibilityListener: (() => void) | null = null;

  mount = (): (() => void) => {
    this.stream = createMonitoringStream((view) => {
      this.snapshot = view.snapshot;
      this.status = view.status;
      this.error = view.error;
    }, { checkSession: getSession });
    if (typeof document !== 'undefined') {
      const handleVisibility = () => {
        if (document.hidden) this.stream?.pause();
        else this.stream?.resume();
      };
      if (document.hidden) this.stream.pause();
      document.addEventListener('visibilitychange', handleVisibility);
      this.removeVisibilityListener = () => {
        document.removeEventListener('visibilitychange', handleVisibility);
      };
    }
    return () => this.dispose();
  };

  refresh = (): void => {
    this.stream?.reconnect();
  };

  dispose = (): void => {
    this.removeVisibilityListener?.();
    this.removeVisibilityListener = null;
    this.stream?.dispose();
    this.stream = null;
  };
}
