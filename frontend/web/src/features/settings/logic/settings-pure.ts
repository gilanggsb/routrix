export const DATABASE_EXPORT_FILENAME = 'routrix-database-export.json';
export const MAX_IMPORT_FILE_BYTES = 2 * 1024 * 1024;

export type DefaultFallbackStrategy = 'fallback' | 'round-robin';

export interface SettingsFormValues {
  fallbackStrategy: DefaultFallbackStrategy;
}

export type ImportFormatKind = 'routrix-v1' | 'legacy-9router' | 'unknown';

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
  return {
    fallbackStrategy: strategy === 'round-robin' ? 'round-robin' : 'fallback'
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
    return {
      ok: true,
      value: {
        ...parsed.value,
        fallbackStrategy: values.fallbackStrategy
      }
    };
  }
  return {
    ok: true,
    value: {
      fallbackStrategy: values.fallbackStrategy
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

/** Summarize counts of key collections inside an exported database bundle. */
export function buildExportSummary(data: Record<string, unknown>): Record<string, unknown> {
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
  URL.revokeObjectURL(url);
}

/** Detect whether a parsed JSON value matches Routrix export v1 or legacy 9router db.json. */
export function detectImportBundleFormat(value: unknown): ImportFormatKind {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    return 'unknown';
  }
  const obj = value as Record<string, unknown>;
  if ('format' in obj || 'schemaVersion' in obj) {
    return obj.format === 'routrix-encrypted-export-v1' && obj.schemaVersion === 2
      ? 'routrix-v1'
      : 'unknown';
  }
  return LEGACY_9ROUTER_KEYS.some((key) => key in obj) ? 'legacy-9router' : 'unknown';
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
      error: 'Unrecognized JSON format. Expected Routrix export v1 or legacy 9router db.json.'
    };
  }
  const obj = parsed as Record<string, unknown>;
  return {
    valid: true,
    format,
    error: '',
    counts: {
      connections: Array.isArray(obj.providerConnections) ? obj.providerConnections.length : 0,
      nodes: Array.isArray(obj.providerNodes) ? obj.providerNodes.length : 0,
      proxyPools: Array.isArray(obj.proxyPools) ? obj.proxyPools.length : 0,
      keys: Array.isArray(obj.apiKeys) ? obj.apiKeys.length : 0,
      combos: Array.isArray(obj.combos) ? obj.combos.length : 0,
      customModels: Array.isArray(obj.customModels) ? obj.customModels.length : 0
    }
  };
}
