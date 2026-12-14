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

export interface AreaChartPoint {
  dateKey: string;
  value: number;
  x: number;
  y: number;
  requests: number | null;
  tokens: number | null;
  cost: number | null;
}

export interface AreaChartGeometry {
  points: AreaChartPoint[];
  linePath: string;
  areaPath: string;
  yTicks: Array<{ value: number; y: number; label: string }>;
  plotLeft: number;
  plotRight: number;
  plotTop: number;
  plotBottom: number;
}

export function formatMetricAxisValue(value: number, metric: DailyMetric): string {
  if (metric === 'cost') return formatEstimatedUsd(value);
  if (metric === 'requests') return Math.round(value).toLocaleString('en-US');
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}K`;
  return Math.round(value).toLocaleString('en-US');
}

function smoothPath(points: Array<{ x: number; y: number }>, baselineY: number): string {
  if (points.length === 0) return '';
  if (points.length === 1) return `M ${points[0].x.toFixed(1)} ${points[0].y.toFixed(1)}`;
  let path = `M ${points[0].x.toFixed(1)} ${points[0].y.toFixed(1)}`;
  for (let i = 0; i < points.length - 1; i++) {
    const p0 = points[Math.max(0, i - 1)];
    const p1 = points[i];
    const p2 = points[i + 1];
    const p3 = points[Math.min(points.length - 1, i + 2)];
    const cp1x = p1.x + (p2.x - p0.x) / 6;
    const cp1y = Math.min(baselineY, Math.max(0, p1.y + (p2.y - p0.y) / 6));
    const cp2x = p2.x - (p3.x - p1.x) / 6;
    const cp2y = Math.min(baselineY, Math.max(0, p2.y - (p3.y - p1.y) / 6));
    path += ` C ${cp1x.toFixed(1)} ${cp1y.toFixed(1)}, ${cp2x.toFixed(1)} ${cp2y.toFixed(1)}, ${p2.x.toFixed(1)} ${p2.y.toFixed(1)}`;
  }
  return path;
}

export function buildAreaChartGeometry(
  days: ReturnType<typeof dailyUsage>,
  metric: DailyMetric,
  width = 1040,
  height = 175
): AreaChartGeometry {
  const plotLeft = 44;
  const plotRight = width - 14;
  const plotTop = 14;
  const plotBottom = height - 26;
  const plotW = Math.max(1, plotRight - plotLeft);
  const plotH = Math.max(1, plotBottom - plotTop);

  const values = days.map((d) => Math.max(0, d[metric] ?? 0));
  const maxVal = Math.max(0, ...values);
  const scaleMax = maxVal > 0 ? maxVal * 1.08 : 1;

  const points: AreaChartPoint[] = days.map((d, idx) => {
    const x = days.length === 1 ? plotLeft + plotW / 2 : plotLeft + (idx / (days.length - 1)) * plotW;
    const val = Math.max(0, d[metric] ?? 0);
    const y = plotBottom - (val / scaleMax) * plotH;
    return { dateKey: d.dateKey, value: val, x, y, requests: d.requests, tokens: d.tokens, cost: d.cost };
  });

  const linePath = smoothPath(points, plotBottom);
  const areaPath = points.length >= 2
    ? `${linePath} L ${points[points.length - 1].x.toFixed(1)} ${plotBottom.toFixed(1)} L ${points[0].x.toFixed(1)} ${plotBottom.toFixed(1)} Z`
    : '';

  const tickCount = 4;
  const yTicks = Array.from({ length: tickCount + 1 }, (_, i) => {
    const ratio = i / tickCount;
    const value = scaleMax * ratio;
    const y = plotBottom - ratio * plotH;
    return { value, y, label: formatMetricAxisValue(value, metric) };
  });

  return { points, linePath, areaPath, yTicks, plotLeft, plotRight, plotTop, plotBottom };
}

function finiteNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}
