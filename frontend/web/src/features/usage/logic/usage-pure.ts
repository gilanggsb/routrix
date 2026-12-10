import type { RequestDetailItem, UsageStatsResponse } from '../../../lib/api-client';

/** Format prompt / completion token counts for usage summary card display. */
export function formatTokensSummary(stats: UsageStatsResponse | null): string {
  return `${stats?.totalPromptTokens ?? 0} / ${stats?.totalCompletionTokens ?? 0}`;
}

/** Format estimated USD cost with four decimal places for usage summary card display. */
export function formatCostUsd(stats: UsageStatsResponse | null): string {
  return `$${(stats?.totalCost ?? 0).toFixed(4)}`;
}

/** Toggle selected request detail item for JSON inspection. */
export function toggleSelectedDetail(
  current: RequestDetailItem | null,
  target: RequestDetailItem
): RequestDetailItem | null {
  return current?.id === target.id ? null : target;
}

/** Format request detail payload for indented preview display. */
export function formatDetailJson(detail: RequestDetailItem): string {
  return JSON.stringify(detail.data, null, 2);
}
