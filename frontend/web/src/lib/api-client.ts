import {
  authenticatedGet,
  authenticatedMutation,
  confirmSessionDenied,
  type getSession
} from '../features/auth/services/auth-api.ts';

/** The last test of a saved connection or node, as the server keeps it. */
export interface StoredTest {
  ok: boolean;
  status: number | null;
  error: string;
  testedAt: string;
}

export interface ProviderConnection {
  id: string;
  provider: string;
  authType: string;
  name: string;
  email: string | null;
  priority: number;
  isActive: boolean;
  data: Record<string, unknown>;
  createdAt: string;
  updatedAt: string;
  lastTest?: StoredTest | null;
}

export interface ProviderNode {
  id: string;
  type: string;
  name: string;
  data: Record<string, unknown>;
  createdAt: string;
  updatedAt: string;
  lastTest?: StoredTest | null;
}

export interface ApiKeyUsageSummary {
  dailyTokens: number;
  monthlyTokens: number;
  lifetimeTokens: number;
}

export interface ApiKeyMeta {
  id: string;
  name: string;
  machineId: string | null;
  isActive: boolean;
  createdAt: string;
  accessRestricted: boolean;
  accessAllow: string | null;
  dailyTokenLimit?: number | null;
  monthlyTokenLimit?: number | null;
  lifetimeTokenLimit?: number | null;
  rpmLimit?: number | null;
  concurrentLimit?: number | null;
  /** Per-key privacy override. null = the key follows the global policy. */
  privacyPolicy?: ApiKeyPrivacyPolicy | null;
  usage?: ApiKeyUsageSummary;
}

/** Only the fields a key may override. Allowlist and custom rules stay global. */
export interface ApiKeyPrivacyPolicy {
  mode?: string;
  categories?: Record<string, string>;
  disabledRules?: string[];
  ruleActions?: Record<string, string>;
  onGuardFailure?: string;
}

export interface ComboItem {
  id: string;
  name: string;
  kind: string;
  models: unknown[];
  createdAt: string;
  updatedAt: string;
}

export interface ProxyPool {
  id: string;
  isActive: boolean;
  testStatus: string | null;
  data: Record<string, unknown>;
  createdAt: string;
  updatedAt: string;
}

export interface UsageHistoryItem {
  id: number;
  timestamp: string;
  provider: string | null;
  model: string | null;
  requestedModel?: string | null;
  connectionId: string | null;
  apiKeyId: string | null;
  endpoint: string | null;
  promptTokens: number;
  completionTokens: number;
  cachedTokens?: number;
  cost: number;
}

export interface UsageDailyItem {
  dateKey: string;
  data: Record<string, unknown>;
}

export interface UsageStatsResponse {
  totalRequests: number;
  totalPromptTokens: number;
  totalCompletionTokens: number;
  totalCachedTokens?: number;
  totalCost: number;
  daily: UsageDailyItem[];
  history: UsageHistoryItem[];
}

export interface UsageBreakdownItem {
  id: string | null;
  label: string;
  missing: boolean;
  requests: number;
  promptTokens: number;
  completionTokens: number;
  cachedTokens?: number;
  totalTokens: number;
  cost: number;
  lastUsed?: string | null;
}

export interface UsageModelProviderDetail {
  model: string;
  providerId: string | null;
  providerLabel: string;
  providerMissing: boolean;
  requestedModel?: string | null;
  requests: number;
  promptTokens: number;
  completionTokens: number;
  cachedTokens: number;
  totalTokens: number;
  cost: number;
  lastUsed?: string | null;
}

export interface UsageBreakdownDimension {
  items: UsageBreakdownItem[];
  truncated: boolean;
}

export interface UsageBreakdownResponse {
  period: string;
  start: string | null;
  end: string | null;
  limit: number;
  providers: UsageBreakdownDimension;
  models: UsageBreakdownDimension;
  accounts: UsageBreakdownDimension;
  apiKeys: UsageBreakdownDimension;
  modelDetails?: UsageModelProviderDetail[];
}

export interface RequestDetailItem {
  id: string;
  timestamp: string;
  provider: string | null;
  model: string | null;
  requestedModel?: string | null;
  connectionId: string | null;
  status: number;
  data: Record<string, unknown>;
}

export type ApiCallResult<T> =
  | { ok: true; status: number; data: T }
  | { ok: false; status: number; error: string };

/** Add the fixed `reason` (and rule id) of a privacy policy 400 to its error text. */
function withPolicyDetail(error: string, body: unknown): string {
  if (typeof body !== 'object' || body === null) return error;
  const { reason, ruleId, field } = body as { reason?: unknown; ruleId?: unknown; field?: unknown };
  if (typeof reason !== 'string' || reason === '') return error;
  if (typeof ruleId === 'string' && ruleId !== '') {
    return `${error}: custom rule '${ruleId}': ${reason}`;
  }
  // A rule-control field (allowlist, disabledRules, ...) is named so the UI can show it under that input.
  return typeof field === 'string' && field !== ''
    ? `${error}: field '${field}': ${reason}`
    : `${error}: ${reason}`;
}

export async function apiRequest<T>(
  path: string,
  options: {
    method?: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
    body?: unknown;
    extraHeaders?: Record<string, string>;
    allowReauthDenied?: boolean;
    checkSession?: typeof getSession;
    redirect?: (url: string) => void;
  } = {}
): Promise<ApiCallResult<T>> {
  const method = options.method ?? 'GET';
  const raw =
    method === 'GET'
      ? await authenticatedGet(path, options.extraHeaders)
      : await authenticatedMutation(path, method, options.body, options.extraHeaders);

  if (raw.kind === 'password-change-required') {
    return { ok: false, status: 403, error: 'Change your password to continue.' };
  }

  if (raw.kind !== 'response') {
    if (raw.kind === 'unavailable') {
      return { ok: false, status: 503, error: 'Server is unavailable.' };
    }
    if (!options.allowReauthDenied) {
      await confirmSessionDenied(options.checkSession, options.redirect);
    }
    return { ok: false, status: 401, error: 'Authentication required.' };
  }

  const { response } = raw;
  if (response.status === 401 && !options.allowReauthDenied) {
    if (await confirmSessionDenied(options.checkSession, options.redirect)) {
      return { ok: false, status: 401, error: 'Session expired. Please sign in again.' };
    }
  }

  let parsed: unknown = null;
  if (response.status !== 204) {
    try {
      parsed = await response.json();
    } catch {
      parsed = null;
    }
  }

  if (!response.ok) {
    const serverError =
      typeof parsed === 'object' &&
      parsed !== null &&
      'error' in parsed &&
      typeof (parsed as { error: unknown }).error === 'string'
        ? (parsed as { error: string }).error
        : `Request failed with status ${response.status}`;
    return { ok: false, status: response.status, error: withPolicyDetail(serverError, parsed) };
  }

  return { ok: true, status: response.status, data: parsed as T };
}

export function formatApiError(result: { status: number; error: string }): string {
  if (result.status === 400) {
    return `Request rejected (400): ${result.error}`;
  }
  return result.error;
}
