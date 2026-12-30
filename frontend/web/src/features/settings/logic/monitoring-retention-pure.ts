export type MonitoringFlushMinutes = 0 | 1 | 5 | 15 | 30 | 60;
export type MonitoringRetentionHours = 1 | 6 | 12 | 24 | 72 | 168;

export interface MonitoringRetentionValues {
  flushMinutes: MonitoringFlushMinutes;
  retentionHours: MonitoringRetentionHours;
}

export const DEFAULT_MONITORING_RETENTION: MonitoringRetentionValues = { flushMinutes: 5, retentionHours: 24 };

const FLUSH_OPTIONS = [0, 1, 5, 15, 30, 60] as const;
const RETENTION_OPTIONS = [1, 6, 12, 24, 72, 168] as const;

export function extractMonitoringRetentionValues(settings: Record<string, unknown>): MonitoringRetentionValues {
  const flush = settings.monitoringFlushIntervalMinutes;
  const retention = settings.monitoringRecentRetentionHours;
  return {
    flushMinutes: FLUSH_OPTIONS.includes(flush as MonitoringFlushMinutes) ? flush as MonitoringFlushMinutes : 5,
    retentionHours: RETENTION_OPTIONS.includes(retention as MonitoringRetentionHours) ? retention as MonitoringRetentionHours : 24
  };
}

export function buildMonitoringRetentionPatch(values: MonitoringRetentionValues): Record<string, number> {
  return {
    monitoringFlushIntervalMinutes: values.flushMinutes,
    monitoringRecentRetentionHours: values.retentionHours
  };
}

export function formatMonitoringStorageStatus(status: unknown): string {
  if (status === 'off') return 'Off';
  if (status === 'empty') return 'Empty';
  if (status === 'saved') return 'Saved';
  if (status === 'error') return 'Error';
  if (status === 'unavailable') return 'Unavailable';
  return 'Unknown';
}

/** Format logical checkpoint bytes concisely without hiding zero. */
export function formatMonitoringBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) return 'Unavailable';
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${Math.round(Math.max(0, bytes))} B`;
}

/** Confirm only when transitioning disk persistence from enabled to Off. */
export function needsOffConfirmation(
  savedFlushMinutes: MonitoringFlushMinutes,
  nextFlushMinutes: MonitoringFlushMinutes
): boolean {
  return savedFlushMinutes !== 0 && nextFlushMinutes === 0;
}
