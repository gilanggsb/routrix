export type NerModelState =
  | 'not_installed'
  | 'downloading'
  | 'verifying'
  | 'ready'
  | 'update_available'
  | 'failed'
  | 'unavailable';

export interface NerStatusResponse {
  state: NerModelState;
  model: string;
  license: string;
  installedVersion: string | null;
  version?: string;
  downloadBytes?: number;
  bytes?: number;
  total?: number;
  reason?: string;
}

export interface NerConfirmDetails {
  title: string;
  confirmLabel: string;
  model: string;
  downloadSize: string;
  diskUse: string;
  expectedRam: string;
  scanSpeed: string;
  profileNote: string;
  privacyNote: string;
  license: string;
  isUpdate: boolean;
}

export type NerBadgeTone = 'neutral' | 'info' | 'ok' | 'warn' | 'danger';

export interface NerBadgeInfo {
  label: string;
  tone: NerBadgeTone;
}

export const NER_DEFAULT_MODEL = 'knowledgator/gliner-pii-base-v1.0 (int8)';
export const NER_DEFAULT_LICENSE = 'Apache-2.0';

/** "1 minute" or "15 minutes". */
export function formatIdleMinutes(minutes: number): string {
  return `${minutes} ${minutes === 1 ? 'minute' : 'minutes'}`;
}

export function nerExpectedRam(idleUnloadMinutes: number): string {
  return `about 0.5 GB while loaded, up to about 0.8 GB under load (2 scans at a time; the Parallel scans setting can lower it). Freed after ${formatIdleMinutes(idleUnloadMinutes)} idle.`;
}
export const NER_SCAN_SPEED = 'about 1 to 1.5 s per 5 KB of text';
export const NER_PROFILE_NOTE = 'The Recommended preset keeps person and address on log only.';
export const NER_MODEL_MISSING_STATUS = 'Model not installed — only address cues run';
export const NER_FALLBACK_DOWNLOAD_LABEL = '~222 MB';
export const NER_FALLBACK_DISK_LABEL = '~240 MB';
export const NER_PRIVACY_NOTE =
  'Prompt text stays on this server. Nothing is sent to an external service.';
export const NER_ADDRESS_CUES_NOTE =
  'Indonesian address patterns (Jl., RT/RW, Kel./Kec., postal code) work as soon as detection is on, even before the model finishes downloading.';

/** Extracted ONNX Runtime shared library overhead over the compressed archive (~20 MB). */
const ORT_EXTRACT_OVERHEAD_BYTES = 20 * 1024 * 1024;
const KB = 1024;
const MB = 1024 * 1024;
const GB = 1024 * 1024 * 1024;

const KNOWN_STATES = new Set<string>([
  'not_installed',
  'downloading',
  'verifying',
  'ready',
  'update_available',
  'failed',
  'unavailable'
]);

/** Format a byte count into a short human-readable string (B, KB, MB, GB). */
export function formatNerBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes >= GB) return `${(bytes / GB).toFixed(2)} GB`;
  if (bytes >= MB) return `${(bytes / MB).toFixed(1)} MB`;
  if (bytes >= KB) return `${(bytes / KB).toFixed(1)} KB`;
  return `${Math.round(bytes)} B`;
}

/** Progress percentage (0..100) and byte counter label for an active download. */
export function downloadProgress(
  bytes?: number,
  total?: number
): { percent: number; label: string } {
  const safeBytes = typeof bytes === 'number' && Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  const safeTotal = typeof total === 'number' && Number.isFinite(total) && total > 0 ? total : 0;
  if (safeTotal === 0) {
    return { percent: 0, label: `${formatNerBytes(safeBytes)} downloaded` };
  }
  const clamped = Math.min(safeBytes, safeTotal);
  const percent = Math.min(100, Math.max(0, Math.round((clamped / safeTotal) * 100)));
  return {
    percent,
    label: `${formatNerBytes(clamped)} / ${formatNerBytes(safeTotal)} (${percent}%)`
  };
}

/** Button label while a model download starts or runs. */
export function nerDownloadLabel(status: NerStatusResponse | null): string {
  if (status?.state === 'verifying') return 'Verifying…';
  if (status?.state === 'downloading') {
    return `Downloading… ${downloadProgress(status.bytes, status.total).percent}%`;
  }
  return 'Starting download…';
}

/** Build the metadata shown in the download or update confirmation dialog. */
export function buildNerConfirmDetails(
  status: NerStatusResponse | null,
  idleUnloadMinutes: number
): NerConfirmDetails {
  const isUpdate = status?.state === 'update_available';
  const hasSize =
    typeof status?.downloadBytes === 'number' &&
    Number.isFinite(status.downloadBytes) &&
    status.downloadBytes > 0;
  const downloadSize = hasSize ? formatNerBytes(status.downloadBytes!) : NER_FALLBACK_DOWNLOAD_LABEL;
  const diskUse = hasSize
    ? `~${formatNerBytes(status.downloadBytes! + ORT_EXTRACT_OVERHEAD_BYTES)}`
    : NER_FALLBACK_DISK_LABEL;

  return {
    title: isUpdate ? 'Update name and address model' : 'Enable name and address detection',
    confirmLabel: isUpdate ? 'Download update' : 'Download and enable',
    model: status?.model || NER_DEFAULT_MODEL,
    downloadSize,
    diskUse,
    expectedRam: nerExpectedRam(idleUnloadMinutes),
    scanSpeed: NER_SCAN_SPEED,
    profileNote: NER_PROFILE_NOTE,
    privacyNote: NER_PRIVACY_NOTE,
    license: status?.license || NER_DEFAULT_LICENSE,
    isUpdate
  };
}

/** Status badge copy and semantic tone for the section header. */
export function nerStatusBadge(state: NerModelState | 'loading'): NerBadgeInfo {
  switch (state) {
    case 'loading':
      return { label: 'Checking…', tone: 'neutral' };
    case 'not_installed':
      return { label: 'Not installed', tone: 'neutral' };
    case 'downloading':
      return { label: 'Downloading', tone: 'info' };
    case 'verifying':
      return { label: 'Verifying', tone: 'info' };
    case 'ready':
      return { label: 'Ready', tone: 'ok' };
    case 'update_available':
      return { label: 'Update available', tone: 'warn' };
    case 'failed':
      return { label: 'Failed', tone: 'danger' };
    case 'unavailable':
      return { label: 'Unavailable', tone: 'neutral' };
  }
}

/** Plain-word error message for failed installs. */
export function nerFailureMessage(reason?: string): string {
  const trimmed = typeof reason === 'string' ? reason.trim() : '';
  return trimmed || 'The model download failed. Check the connection and try again.';
}

/** True while a background download or checksum check is in progress. */
export function isNerPollingState(state: NerModelState | null | undefined): boolean {
  return state === 'downloading' || state === 'verifying';
}

function optionalFiniteNumber(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined;
}

/** Defensive parser for GET/POST/DELETE /api/privacy/ner responses. */
export function parseNerStatus(raw: unknown): NerStatusResponse | null {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return null;
  const obj = raw as Record<string, unknown>;
  if (typeof obj.state !== 'string' || !KNOWN_STATES.has(obj.state)) return null;
  return {
    state: obj.state as NerModelState,
    model: typeof obj.model === 'string' && obj.model ? obj.model : NER_DEFAULT_MODEL,
    license: typeof obj.license === 'string' && obj.license ? obj.license : NER_DEFAULT_LICENSE,
    installedVersion: typeof obj.installedVersion === 'string' ? obj.installedVersion : null,
    version: typeof obj.version === 'string' ? obj.version : undefined,
    downloadBytes: optionalFiniteNumber(obj.downloadBytes),
    bytes: optionalFiniteNumber(obj.bytes),
    total: optionalFiniteNumber(obj.total),
    reason: typeof obj.reason === 'string' ? obj.reason : undefined
  };
}
