import type { ApiKeyMeta } from '../../../lib/api-client.ts';
import type { ApiKeyLimitsPayload } from '../services/keys-api.ts';

export const MAX_SAFE_LIMIT = 9_007_199_254_740_991;

export type LimitFieldKey = keyof ApiKeyLimitsPayload;

export interface KeyLimitFieldDraft {
  unlimited: boolean;
  rawValue: string;
}

export type ApiKeyLimitsDraft = Record<LimitFieldKey, KeyLimitFieldDraft>;

export type LimitSection = 'tokens' | 'speed';

export interface LimitFieldSpec {
  key: LimitFieldKey;
  section: LimitSection;
  label: string;
  hint: string;
  unit: string;
  placeholder: string;
}

export const LIMIT_FIELD_SPECS: ReadonlyArray<LimitFieldSpec> = [
  {
    key: 'dailyTokenLimit',
    section: 'tokens',
    label: 'Daily limit',
    hint: 'Resets every day (00:00 UTC).',
    unit: 'tokens',
    placeholder: 'e.g. 100000'
  },
  {
    key: 'monthlyTokenLimit',
    section: 'tokens',
    label: 'Monthly limit',
    hint: 'Resets on the 1st of each month (00:00 UTC).',
    unit: 'tokens',
    placeholder: 'e.g. 2000000'
  },
  {
    key: 'lifetimeTokenLimit',
    section: 'tokens',
    label: 'Total limit',
    hint: 'Max tokens ever for this key (never resets).',
    unit: 'tokens',
    placeholder: 'e.g. 10000000'
  },
  {
    key: 'rpmLimit',
    section: 'speed',
    label: 'Requests per minute',
    hint: 'Max requests allowed per minute.',
    unit: 'req/min',
    placeholder: 'e.g. 60'
  },
  {
    key: 'concurrentLimit',
    section: 'speed',
    label: 'Parallel requests',
    hint: 'Max requests running at the same time.',
    unit: 'at once',
    placeholder: 'e.g. 5'
  }
];

function fieldDraftFromValue(value: number | null | undefined): KeyLimitFieldDraft {
  if (value === null || value === undefined) {
    return { unlimited: true, rawValue: '' };
  }
  return { unlimited: false, rawValue: String(value) };
}

/** Initialize the five independent limit draft fields from API key metadata. */
export function limitsDraftFromMeta(key: ApiKeyMeta | null): ApiKeyLimitsDraft {
  return {
    dailyTokenLimit: fieldDraftFromValue(key?.dailyTokenLimit),
    monthlyTokenLimit: fieldDraftFromValue(key?.monthlyTokenLimit),
    lifetimeTokenLimit: fieldDraftFromValue(key?.lifetimeTokenLimit),
    rpmLimit: fieldDraftFromValue(key?.rpmLimit),
    concurrentLimit: fieldDraftFromValue(key?.concurrentLimit)
  };
}

/** Parse one limit field, rejecting blank-to-zero, decimals, non-positive, and unsafe integers. */
export function parseLimitField(
  field: KeyLimitFieldDraft,
  label: string
): { ok: true; value: number | null } | { ok: false; error: string } {
  if (field.unlimited) {
    return { ok: true, value: null };
  }
  const trimmed = field.rawValue.trim();
  if (!trimmed) {
    return {
      ok: false,
      error: `${label} needs a positive whole number or "No limit" checked.`
    };
  }
  if (!/^[0-9]+$/.test(trimmed)) {
    return {
      ok: false,
      error: `${label} must be a positive whole number.`
    };
  }
  const parsed = Number(trimmed);
  if (!Number.isSafeInteger(parsed) || parsed < 1 || parsed > MAX_SAFE_LIMIT) {
    return {
      ok: false,
      error: `${label} must be between 1 and ${MAX_SAFE_LIMIT.toLocaleString()}.`
    };
  }
  return { ok: true, value: parsed };
}

/** Validate all five limit inputs and build a partial PUT payload containing only limit keys. */
export function buildLimitsPayload(
  draft: ApiKeyLimitsDraft
): { ok: true; payload: ApiKeyLimitsPayload } | { ok: false; error: string } {
  const result: Partial<ApiKeyLimitsPayload> = {};
  for (const spec of LIMIT_FIELD_SPECS) {
    const parsed = parseLimitField(draft[spec.key], spec.label);
    if (!parsed.ok) {
      return parsed;
    }
    result[spec.key] = parsed.value;
  }
  return { ok: true, payload: result as ApiKeyLimitsPayload };
}

function fmtCount(value: number): string {
  return Math.max(0, Math.trunc(value)).toLocaleString('en-US');
}

export interface LimitSummaryChip {
  key: LimitFieldKey;
  text: string;
  title: string;
}

/** Format a clean, everyday summary showing only active limits (or "No limits"). */
export function formatKeyLimitSummary(key: ApiKeyMeta): {
  items: LimitSummaryChip[];
  emptyLabel: string;
  hasAnyLimit: boolean;
} {
  const usage = key.usage ?? { dailyTokens: 0, monthlyTokens: 0, lifetimeTokens: 0 };
  const items: LimitSummaryChip[] = [];

  if (key.dailyTokenLimit != null) {
    items.push({
      key: 'dailyTokenLimit',
      text: `Daily: ${fmtCount(usage.dailyTokens)} / ${fmtCount(key.dailyTokenLimit)} tokens`,
      title: 'Tokens used today; resets daily at 00:00 UTC.'
    });
  }
  if (key.monthlyTokenLimit != null) {
    items.push({
      key: 'monthlyTokenLimit',
      text: `Monthly: ${fmtCount(usage.monthlyTokens)} / ${fmtCount(key.monthlyTokenLimit)} tokens`,
      title: 'Tokens used this month; resets on the 1st at 00:00 UTC.'
    });
  }
  if (key.lifetimeTokenLimit != null) {
    items.push({
      key: 'lifetimeTokenLimit',
      text: `Total: ${fmtCount(usage.lifetimeTokens)} / ${fmtCount(key.lifetimeTokenLimit)} tokens`,
      title: 'All-time tokens used by this key (never resets).'
    });
  }
  if (key.rpmLimit != null) {
    items.push({
      key: 'rpmLimit',
      text: `Speed: ${fmtCount(key.rpmLimit)} req/min`,
      title: 'Max requests per minute (clears if server restarts).'
    });
  }
  if (key.concurrentLimit != null) {
    items.push({
      key: 'concurrentLimit',
      text: `Parallel: ${fmtCount(key.concurrentLimit)} max`,
      title: 'Max requests running at once (clears if server restarts).'
    });
  }

  const emptyLabel =
    usage.lifetimeTokens > 0
      ? `No limits · ${fmtCount(usage.lifetimeTokens)} tokens used`
      : 'No limits';

  return {
    items,
    emptyLabel,
    hasAnyLimit: items.length > 0
  };
}
