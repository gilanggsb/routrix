import { apiRequest, type ApiCallResult } from '../../../lib/api-client';
import { API_ROUTES } from '../../../lib/routes';

export type PrivacyFindingsDays = 7 | 30 | 90;

/** Counts split by the action taken. */
export interface PrivacyFindingsSplit {
  total: number;
  blocked: number;
  redacted: number;
  logOnly: number;
}

export interface PrivacyFindingsCategory extends PrivacyFindingsSplit {
  category: string;
}

export interface PrivacyFindingsRule extends PrivacyFindingsSplit {
  ruleId: string;
  category: string;
}

export interface PrivacyFindingsApiKey extends PrivacyFindingsSplit {
  /** Null when the request had no API key (Local Chat). */
  apiKeyId: string | null;
  /** Key name, "No key / Local Chat", or "Deleted key". */
  name: string;
  deleted: boolean;
}

export interface PrivacyFindingsDay extends PrivacyFindingsSplit {
  /** UTC day, YYYY-MM-DD. One entry per day of the window, zero-filled. */
  day: string;
}

export interface PrivacyHeuristicPrefix {
  prefix: string;
  count: number;
  lastSeenAt: string;
}

/** Counts, rule ids and safe prefixes only. Matched values are never stored. */
export interface PrivacyFindings {
  days: PrivacyFindingsDays;
  totals: PrivacyFindingsSplit;
  byCategory: PrivacyFindingsCategory[];
  /** Top 10 rules, highest first. */
  topRules: PrivacyFindingsRule[];
  /** Window count for every rule id (use it for the Custom rules tab). */
  ruleCounts: Record<string, number>;
  byApiKey: PrivacyFindingsApiKey[];
  daily: PrivacyFindingsDay[];
  heuristicPrefixes: PrivacyHeuristicPrefix[];
}

export async function fetchPrivacyFindings(
  days: PrivacyFindingsDays = 7
): Promise<ApiCallResult<PrivacyFindings>> {
  return apiRequest<PrivacyFindings>(`${API_ROUTES.privacyFindings}?days=${days}`, {
    method: 'GET'
  });
}
