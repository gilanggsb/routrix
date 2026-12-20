import type { MonitoringSnapshot, StreamStatus } from '../logic/types.ts';
import { createMonitoringStream, type MonitoringStream } from '../services/monitoring-stream.ts';

export class MonitoringState {
  snapshot = $state<MonitoringSnapshot | null>(null);
  status = $state<StreamStatus>('connecting');
  error = $state<string | null>(null);
  paused = $state(false);
  private stream: MonitoringStream | null = null;

  mount = (): (() => void) => {
    this.stream = createMonitoringStream((view) => {
      this.snapshot = view.snapshot;
      this.status = view.status;
      this.error = view.error;
      this.paused = view.status === 'paused';
    });
    return () => this.dispose();
  };
  pause = (): void => { this.stream?.pause(); this.paused = true; };
  resume = (): void => { this.stream?.resume(); this.paused = false; };
  togglePause = (): void => { if (this.paused) this.resume(); else this.pause(); };
  dispose = (): void => { this.stream?.dispose(); this.stream = null; };
}
