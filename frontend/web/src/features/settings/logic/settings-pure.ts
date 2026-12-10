export const DATABASE_EXPORT_FILENAME = 'routrix-database-export.json';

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
