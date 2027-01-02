import { apiRequest, formatApiError, type ApiCallResult } from '../../../lib/api-client.ts';
import { API_ROUTES, AUTH_HEADERS } from '../../../lib/routes.ts';
import {
  buildPrivacyFirewallPatch,
  parseScanFindings,
  type PrivacyCustomRule,
  type PrivacyFirewallConfig,
  type PrivacyScanFinding
} from '../logic/privacy-pure.ts';

export async function fetchProjectedSettings(): Promise<{
  requireLogin: boolean;
  mitmSudoConfigured: boolean;
  settingsBody: Record<string, unknown>;
  error: string;
}> {
  const [reqLoginRes, settingsRes] = await Promise.all([
    apiRequest<{ requireLogin: boolean }>(API_ROUTES.settingsRequireLogin),
    apiRequest<Record<string, unknown>>(API_ROUTES.settings)
  ]);

  const requireLogin = reqLoginRes.ok ? Boolean(reqLoginRes.data.requireLogin) : true;
  if (!settingsRes.ok) {
    return {
      requireLogin,
      mitmSudoConfigured: false,
      settingsBody: {},
      error: formatApiError(settingsRes)
    };
  }

  const mitmSudoConfigured = Boolean(settingsRes.data.mitmSudoConfigured);
  const copy = { ...settingsRes.data };
  delete copy.mitmSudoConfigured;
  return {
    requireLogin,
    mitmSudoConfigured,
    settingsBody: copy,
    error: ''
  };
}

export interface PricingSyncStatus {
  enabled: boolean;
  intervalHours: number;
  lastSyncedAt: string | null;
  modelCount: number;
  lastError: string | null;
  running: boolean;
  backfilledRows?: number;
}

export async function fetchPricingSyncStatus(): Promise<ApiCallResult<PricingSyncStatus>> {
  return apiRequest<PricingSyncStatus>(API_ROUTES.pricingSync, { method: 'GET' });
}

export async function triggerPricingSync(): Promise<ApiCallResult<PricingSyncStatus>> {
  return apiRequest<PricingSyncStatus>(API_ROUTES.pricingSync, { method: 'POST' });
}

export interface ProbeReferenceStatus {
  enabled: boolean;
  dailyCheck: boolean;
  source: 'ikale' | 'jsdmirror' | 'custom' | 'local';
  version: string | null;
  builtAt: string | null;
  lastCheckedAt: string | null;
  lastError: string | null;
  running: boolean;
}

export async function fetchProbeReferenceStatus(): Promise<ApiCallResult<ProbeReferenceStatus>> {
  return apiRequest<ProbeReferenceStatus>(API_ROUTES.probeReference, { method: 'GET' });
}

export async function refreshProbeReference(): Promise<ApiCallResult<ProbeReferenceStatus>> {
  return apiRequest<ProbeReferenceStatus>(API_ROUTES.probeReferenceRefresh, { method: 'POST' });
}

export interface MonitoringHistoryStatus {
  storedRequests: number;
  capacity: number;
  checkpointBytes: number;
  maxBytes: number;
  lastSavedAtMs: number | null;
  lastCleanupAtMs: number | null;
  status: 'off' | 'empty' | 'saved' | 'error' | 'unavailable';
  error?: string | null;
}

export async function fetchMonitoringHistoryStatus(): Promise<ApiCallResult<MonitoringHistoryStatus>> {
  return apiRequest<MonitoringHistoryStatus>(API_ROUTES.monitoringHistory, { method: 'GET' });
}

export async function clearMonitoringHistory(): Promise<ApiCallResult<unknown>> {
  return apiRequest<unknown>(API_ROUTES.monitoringHistory, { method: 'DELETE' });
}

export async function patchSettings(
  body: Record<string, unknown>
): Promise<ApiCallResult<Record<string, unknown>>> {
  return apiRequest<Record<string, unknown>>(API_ROUTES.settings, {
    method: 'PATCH',
    body
  });
}

export async function patchPrivacyFirewall(
  config: PrivacyFirewallConfig
): Promise<ApiCallResult<Record<string, unknown>>> {
  return patchSettings(buildPrivacyFirewallPatch(config));
}

/**
 * Scan test text with the unsaved rules. The text is sent to the server for this scan only.
 * Errors name the rule id and a fixed reason.
 */
export async function scanPrivacyText(
  text: string,
  rules: PrivacyCustomRule[]
): Promise<ApiCallResult<PrivacyScanFinding[]>> {
  const res = await apiRequest<unknown>(API_ROUTES.privacyScan, {
    method: 'POST',
    body: { text, rules }
  });
  if (!res.ok) return res;
  return { ok: true, status: res.status, data: parseScanFindings(res.data) };
}

export type PrivacyRuleSource = 'builtin' | 'catalog' | 'custom';

export interface PrivacyRuleInfo {
  id: string;
  category: string;
  source: PrivacyRuleSource;
  locked: boolean;
}

/** List every privacy rule (built-in, catalog, custom), sorted by id. */
export async function listPrivacyRules(): Promise<ApiCallResult<{ rules: PrivacyRuleInfo[] }>> {
  return apiRequest<{ rules: PrivacyRuleInfo[] }>(API_ROUTES.privacyRules);
}

/** Header value for the backup passphrase: URL-encoded so any Unicode passphrase is header-safe. */
function passphraseHeaders(passphrase: string): Record<string, string> {
  return passphrase ? { [AUTH_HEADERS.backupPassphrase]: encodeURIComponent(passphrase) } : {};
}

export async function exportDatabaseSnapshot(
  reauthPassword: string,
  backupPassphrase: string
): Promise<ApiCallResult<Record<string, unknown>>> {
  return apiRequest<Record<string, unknown>>(API_ROUTES.settingsDatabase, {
    method: 'GET',
    extraHeaders: {
      [AUTH_HEADERS.reauthPassword]: reauthPassword,
      ...passphraseHeaders(backupPassphrase)
    },
    allowReauthDenied: true
  });
}

export async function importDatabaseSnapshot(
  reauthPassword: string,
  payload: unknown,
  backupPassphrase: string
): Promise<ApiCallResult<{ imported?: boolean }>> {
  return apiRequest<{ imported?: boolean }>(API_ROUTES.settingsDatabase, {
    method: 'POST',
    body: payload,
    extraHeaders: {
      [AUTH_HEADERS.reauthPassword]: reauthPassword,
      ...passphraseHeaders(backupPassphrase)
    },
    allowReauthDenied: true
  });
}

/** Ask the server to restart in place. Needs the dashboard password; answers 202 when accepted. */
export async function restartServer(
  reauthPassword: string
): Promise<ApiCallResult<{ restarting?: boolean }>> {
  return apiRequest<{ restarting?: boolean }>(API_ROUTES.systemRestart, {
    method: 'POST',
    extraHeaders: { [AUTH_HEADERS.reauthPassword]: reauthPassword },
    allowReauthDenied: true
  });
}

/** True when the health route answers within a short time. A refused or hung connection is false. */
export async function pingHealth(timeoutMs = 2000): Promise<boolean> {
  try {
    const response = await fetch(API_ROUTES.health, {
      cache: 'no-store',
      signal: AbortSignal.timeout(timeoutMs)
    });
    return response.ok;
  } catch {
    return false;
  }
}

export interface BuildInfo {
  version: string | null;
  commit: string | null;
  channel: 'release' | 'local';
}

export interface UpdateCheck {
  /** null on a local build. */
  current: string | null;
  latest: string;
  updateAvailable: boolean;
  notesUrl: string;
}

export async function fetchBuildInfo(): Promise<ApiCallResult<BuildInfo>> {
  return apiRequest<BuildInfo>(API_ROUTES.systemVersion);
}

/** Ask the server to look up the latest release. */
export async function checkForUpdate(): Promise<ApiCallResult<UpdateCheck>> {
  return apiRequest<UpdateCheck>(API_ROUTES.systemUpdateCheck, { method: 'POST' });
}

export type UpdateStep = 'check' | 'verify' | 'download' | 'backup' | 'start' | 'rollback';

/** What the update helper on the host last reported. */
export interface HelperStatus {
  state: 'idle' | 'running' | 'succeeded' | 'failed' | 'rolled_back';
  step: UpdateStep | null;
  from: string | null;
  to: string | null;
  message: string;
  /** Server time in seconds. */
  updatedAt: number;
}

export interface UpdaterInfo {
  /** False on a local build and without the helper. */
  available: boolean;
  reason?: string;
  requested: boolean;
  status: HelperStatus | null;
}

export async function fetchUpdater(): Promise<ApiCallResult<UpdaterInfo>> {
  return apiRequest<UpdaterInfo>(API_ROUTES.systemUpdate);
}

/** Ask the update helper to install the latest release. Needs the dashboard password. */
export async function requestUpdate(
  reauthPassword: string
): Promise<ApiCallResult<{ requested?: boolean }>> {
  return apiRequest<{ requested?: boolean }>(API_ROUTES.systemUpdate, {
    method: 'POST',
    extraHeaders: { [AUTH_HEADERS.reauthPassword]: reauthPassword },
    allowReauthDenied: true
  });
}
