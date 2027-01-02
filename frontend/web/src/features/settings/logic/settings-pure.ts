export const DATABASE_EXPORT_FILENAME = 'routrix-database-export.json';
export const MAX_IMPORT_FILE_BYTES = 32 * 1024 * 1024;
export const MIN_BACKUP_PASSPHRASE_LENGTH = 12;

export type DefaultFallbackStrategy = 'fallback' | 'round-robin';
export type UpstreamHandshakeTimeoutSecs = 30 | 60 | 120 | 180;
export type UpstreamIdleTimeoutSecs = 60 | 120 | 300 | 600;

export const UPSTREAM_HANDSHAKE_TIMEOUT_OPTIONS: readonly UpstreamHandshakeTimeoutSecs[] = [
  30, 60, 120, 180
];
export const UPSTREAM_IDLE_TIMEOUT_OPTIONS: readonly UpstreamIdleTimeoutSecs[] = [
  60, 120, 300, 600
];

export type PricingSyncIntervalHours = 6 | 12 | 24 | 168;

export const PRICING_SYNC_INTERVAL_OPTIONS: readonly PricingSyncIntervalHours[] = [6, 12, 24, 168];

export interface PricingSyncFormValues {
  pricingSyncEnabled: boolean;
  pricingSyncIntervalHours: PricingSyncIntervalHours;
}

export const DEFAULT_PRICING_SYNC_VALUES: PricingSyncFormValues = {
  pricingSyncEnabled: true,
  pricingSyncIntervalHours: 24
};

export type ProbeModelSource = 'ikale' | 'jsdmirror' | 'custom' | 'local';

export interface ProbeModelFormValues {
  enabled: boolean;
  dailyCheck: boolean;
  source: ProbeModelSource;
  customSourceUrl: string;
  localDir: string;
}

export const DEFAULT_PROBE_MODEL_VALUES: ProbeModelFormValues = {
  enabled: true,
  dailyCheck: true,
  source: 'ikale',
  customSourceUrl: '',
  localDir: ''
};

export function extractProbeModelValues(
  settingsBody: Record<string, unknown>
): ProbeModelFormValues {
  const raw = settingsBody.probeModel;
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) {
    return { ...DEFAULT_PROBE_MODEL_VALUES };
  }
  const obj = raw as Record<string, unknown>;
  const sourceRaw = typeof obj.source === 'string' ? obj.source : '';
  const source: ProbeModelSource =
    sourceRaw === 'ikale' ||
    sourceRaw === 'jsdmirror' ||
    sourceRaw === 'custom' ||
    sourceRaw === 'local'
      ? sourceRaw
      : DEFAULT_PROBE_MODEL_VALUES.source;
  return {
    enabled: typeof obj.enabled === 'boolean' ? obj.enabled : DEFAULT_PROBE_MODEL_VALUES.enabled,
    dailyCheck:
      typeof obj.dailyCheck === 'boolean' ? obj.dailyCheck : DEFAULT_PROBE_MODEL_VALUES.dailyCheck,
    source,
    customSourceUrl: typeof obj.customSourceUrl === 'string' ? obj.customSourceUrl : '',
    localDir: typeof obj.localDir === 'string' ? obj.localDir : ''
  };
}

export function buildProbeModelPatch(values: ProbeModelFormValues): Record<string, unknown> {
  return {
    probeModel: {
      enabled: values.enabled,
      dailyCheck: values.dailyCheck,
      source: values.source,
      customSourceUrl: values.customSourceUrl.trim(),
      localDir: values.localDir.trim()
    }
  };
}

export interface SettingsFormValues {
  fallbackStrategy: DefaultFallbackStrategy;
  upstreamHandshakeTimeoutSecs: UpstreamHandshakeTimeoutSecs;
  upstreamIdleTimeoutSecs: UpstreamIdleTimeoutSecs;
}

export const DEFAULT_SETTINGS_FORM_VALUES: SettingsFormValues = {
  fallbackStrategy: 'fallback',
  upstreamHandshakeTimeoutSecs: 60,
  upstreamIdleTimeoutSecs: 120
};

/** Validate that a value is one of the allowed pricing sync intervals in hours. */
export function isValidPricingSyncInterval(value: unknown): value is PricingSyncIntervalHours {
  return (
    typeof value === 'number' &&
    (PRICING_SYNC_INTERVAL_OPTIONS as readonly number[]).includes(value)
  );
}

/** Extract pricing catalog sync settings with safe defaults. */
export function extractPricingSyncValues(
  settingsBody: Record<string, unknown>
): PricingSyncFormValues {
  const enabled =
    typeof settingsBody.pricingSyncEnabled === 'boolean'
      ? settingsBody.pricingSyncEnabled
      : DEFAULT_PRICING_SYNC_VALUES.pricingSyncEnabled;
  const interval = isValidPricingSyncInterval(settingsBody.pricingSyncIntervalHours)
    ? settingsBody.pricingSyncIntervalHours
    : DEFAULT_PRICING_SYNC_VALUES.pricingSyncIntervalHours;
  return {
    pricingSyncEnabled: enabled,
    pricingSyncIntervalHours: interval
  };
}

/** Build a settings PATCH payload for pricing catalog sync configuration. */
export function buildPricingSyncPatch(values: PricingSyncFormValues): Record<string, unknown> {
  return {
    pricingSyncEnabled: values.pricingSyncEnabled,
    pricingSyncIntervalHours: values.pricingSyncIntervalHours
  };
}

/** Read the opt-in flag for the Playground usage tool. Anything but `true` is off. */
export function extractChatUsageAccess(settingsBody: Record<string, unknown>): boolean {
  return settingsBody.chatUsageAccess === true;
}

/** Build a settings PATCH payload for the Playground usage tool opt-in. */
export function buildChatUsageAccessPatch(enabled: boolean): Record<string, unknown> {
  return { chatUsageAccess: enabled };
}

/** Read the opt-in flag for the Playground privacy tools. Anything but `true` is off. */
export function extractChatPrivacyAccess(settingsBody: Record<string, unknown>): boolean {
  return settingsBody.chatPrivacyAccess === true;
}

/** Build a settings PATCH payload for the Playground privacy tools opt-in. */
export function buildChatPrivacyAccessPatch(enabled: boolean): Record<string, unknown> {
  return { chatPrivacyAccess: enabled };
}

export type ImportFormatKind = 'routrix-v1' | 'routrix-v2' | 'legacy-9router' | 'unknown';

export interface ImportPreviewSummary {
  valid: boolean;
  format: ImportFormatKind;
  error: string;
  counts?: {
    connections: number;
    nodes: number;
    proxyPools: number;
    keys: number;
    combos: number;
    customModels: number;
  };
}

const LEGACY_9ROUTER_KEYS = [
  'providerConnections',
  'providerNodes',
  'apiKeys',
  'combos',
  'modelAliases',
  'customModels',
  'settings'
] as const;

/** Parse and validate that settings text represents a JSON object. */
export function parseSettingsObject(
  jsonText: string
): { ok: true; value: Record<string, unknown> } | { ok: false; error: string } {
  try {
    const candidate: unknown = JSON.parse(jsonText);
    if (typeof candidate !== 'object' || candidate === null || Array.isArray(candidate)) {
      return { ok: false, error: 'Settings must be a JSON object.' };
    }
    return { ok: true, value: candidate as Record<string, unknown> };
  } catch (err) {
    return {
      ok: false,
      error: err instanceof Error ? err.message : 'Invalid settings JSON.'
    };
  }
}

/** Extract user-editable form fields from projected server settings. */
export function extractSettingsFormValues(
  settingsBody: Record<string, unknown>
): SettingsFormValues {
  const strategy = settingsBody.fallbackStrategy;
  const handshake = settingsBody.upstreamHandshakeTimeoutSecs;
  const idle = settingsBody.upstreamIdleTimeoutSecs;
  return {
    fallbackStrategy: strategy === 'round-robin' ? 'round-robin' : 'fallback',
    upstreamHandshakeTimeoutSecs:
      typeof handshake === 'number' &&
      (UPSTREAM_HANDSHAKE_TIMEOUT_OPTIONS as readonly number[]).includes(handshake)
        ? (handshake as UpstreamHandshakeTimeoutSecs)
        : DEFAULT_SETTINGS_FORM_VALUES.upstreamHandshakeTimeoutSecs,
    upstreamIdleTimeoutSecs:
      typeof idle === 'number' &&
      (UPSTREAM_IDLE_TIMEOUT_OPTIONS as readonly number[]).includes(idle)
        ? (idle as UpstreamIdleTimeoutSecs)
        : DEFAULT_SETTINGS_FORM_VALUES.upstreamIdleTimeoutSecs
  };
}

/** Build a non-secret settings PATCH payload from structured form values and optional advanced JSON. */
export function buildSettingsPatch(
  values: SettingsFormValues,
  advancedJsonText?: string
): { ok: true; value: Record<string, unknown> } | { ok: false; error: string } {
  if (advancedJsonText !== undefined && advancedJsonText.trim() !== '') {
    const parsed = parseSettingsObject(advancedJsonText);
    if (!parsed.ok) return parsed;
    // Owned by the Usage and Privacy pages. The loaded JSON may be stale and would reset them.
    const { chatUsageAccess: _usage, chatPrivacyAccess: _privacy, ...advanced } = parsed.value;
    return {
      ok: true,
      value: {
        ...advanced,
        fallbackStrategy: values.fallbackStrategy,
        upstreamHandshakeTimeoutSecs: values.upstreamHandshakeTimeoutSecs,
        upstreamIdleTimeoutSecs: values.upstreamIdleTimeoutSecs
      }
    };
  }
  return {
    ok: true,
    value: {
      fallbackStrategy: values.fallbackStrategy,
      upstreamHandshakeTimeoutSecs: values.upstreamHandshakeTimeoutSecs,
      upstreamIdleTimeoutSecs: values.upstreamIdleTimeoutSecs
    }
  };
}

/** Parse database import payload text and return normalized error copy on failure. */
export function parseImportPayload(
  jsonText: string
): { ok: true; value: unknown } | { ok: false; error: string } {
  try {
    return { ok: true, value: JSON.parse(jsonText) };
  } catch {
    return { ok: false, error: 'Import payload must be valid JSON.' };
  }
}

/** Backup passphrases need at least 12 characters (the server enforces the same rule). */
export function isValidBackupPassphrase(passphrase: string): boolean {
  return Array.from(passphrase).length >= MIN_BACKUP_PASSPHRASE_LENGTH;
}

/** Validate dashboard password, backup passphrase length, and passphrase confirmation. */
export function validateBackupExportInput(
  password: string,
  passphrase: string,
  confirmPassphrase: string
): string {
  if (!password) {
    return 'Re-authentication password is required for database export.';
  }
  if (!isValidBackupPassphrase(passphrase)) {
    return `Backup passphrase must be at least ${MIN_BACKUP_PASSPHRASE_LENGTH} characters.`;
  }
  if (passphrase !== confirmPassphrase) {
    return 'Backup passphrase and confirmation do not match.';
  }
  return '';
}

/** Summarize counts of key collections inside an exported database bundle. */
export function buildExportSummary(data: Record<string, unknown>): Record<string, unknown> {
  if (data.format === 'routrix-encrypted-export-v2') {
    // The v2 envelope is encrypted. Item counts come from its clear-text summary.
    const counts =
      typeof data.summary === 'object' && data.summary !== null
        ? (data.summary as Record<string, unknown>)
        : {};
    return {
      schemaVersion: data.schemaVersion,
      format: data.format,
      providerConnections: Number(counts.providerConnections ?? 0),
      providerNodes: Number(counts.providerNodes ?? 0),
      proxyPools: Number(counts.proxyPools ?? 0),
      apiKeys: Number(counts.apiKeys ?? 0),
      requestDetails: Number(counts.requestDetails ?? 0)
    };
  }
  return {
    schemaVersion: data.schemaVersion,
    format: data.format,
    providerConnections: Array.isArray(data.providerConnections)
      ? data.providerConnections.length
      : 0,
    providerNodes: Array.isArray(data.providerNodes) ? data.providerNodes.length : 0,
    proxyPools: Array.isArray(data.proxyPools) ? data.proxyPools.length : 0,
    apiKeys: Array.isArray(data.apiKeys) ? data.apiKeys.length : 0,
    requestDetails: Array.isArray(data.requestDetails) ? data.requestDetails.length : 0
  };
}

/** Trigger a client-side JSON file download when running in a browser context. */
export function downloadJsonFile(filename: string, text: string): void {
  if (!text) return;
  const blob = new Blob([text], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

/** Detect whether a parsed JSON value matches Routrix export v1 or legacy 9router db.json. */
export function detectImportBundleFormat(value: unknown): ImportFormatKind {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    return 'unknown';
  }
  const obj = value as Record<string, unknown>;
  if (obj.format === 'routrix-encrypted-export-v2') {
    return typeof obj.ciphertext === 'string' ? 'routrix-v2' : 'unknown';
  }
  if ('format' in obj || 'schemaVersion' in obj) {
    return obj.format === 'routrix-encrypted-export-v1' && obj.schemaVersion === 2
      ? 'routrix-v1'
      : 'unknown';
  }
  return LEGACY_9ROUTER_KEYS.some((key) => key in obj) ? 'legacy-9router' : 'unknown';
}

/** Item count from an array (full bundle) or a plain number (v2 clear-text summary). */
function countOf(value: unknown): number {
  if (Array.isArray(value)) return value.length;
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

/** Summarize an import JSON string for live UI preview before submitting. */
export function summarizeImportCandidate(jsonText: string): ImportPreviewSummary {
  if (!jsonText.trim()) {
    return { valid: false, format: 'unknown', error: '' };
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch {
    return { valid: false, format: 'unknown', error: 'Import payload must be valid JSON.' };
  }
  const format = detectImportBundleFormat(parsed);
  if (format === 'unknown' || typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    return {
      valid: false,
      format: 'unknown',
      error: 'Unrecognized JSON format. Expected Routrix export v1/v2 or legacy 9router db.json.'
    };
  }
  const obj = parsed as Record<string, unknown>;
  const source =
    format === 'routrix-v2' && typeof obj.summary === 'object' && obj.summary !== null
      ? (obj.summary as Record<string, unknown>)
      : obj;
  return {
    valid: true,
    format,
    error: '',
    counts: {
      connections: countOf(source.providerConnections),
      nodes: countOf(source.providerNodes),
      proxyPools: countOf(source.proxyPools),
      keys: countOf(source.apiKeys),
      combos: countOf(source.combos),
      customModels: countOf(source.customModels)
    }
  };
}
