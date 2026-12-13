import type { UsageDailyItem } from '../../../lib/api-client';

export function formatEstimatedUsd(value: unknown): string {
  if (typeof value !== 'number' || !Number.isFinite(value)) return '—';
  if (value === 0) return '$0.0000';
  if (Math.abs(value) < 0.0001) return `$${value.toExponential(2)}`;
  return `$${value.toFixed(4)}`;
}

export function dailyUsage(daily: UsageDailyItem[] | null | undefined) {
  return [...(daily ?? [])].sort((a, b) => a.dateKey.localeCompare(b.dateKey)).map(({ dateKey, data }) => ({
    dateKey,
    requests: finiteNumber(data?.requests),
    tokens: finiteNumber(data?.totalTokens),
    cost: finiteNumber(data?.cost)
  }));
}

export type DailyMetric = 'requests' | 'tokens' | 'cost';

export function dailyBarWidths(days: ReturnType<typeof dailyUsage>, metric: DailyMetric): number[] {
  const values = days.map((day) => Math.max(0, day[metric] ?? 0));
  const max = Math.max(0, ...values);
  return values.map((value) => max > 0 ? value / max * 100 : 0);
}

function finiteNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}
