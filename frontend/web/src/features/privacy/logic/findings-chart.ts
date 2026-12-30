import type { DayRow, Split } from './findings.ts';

/** Series colors for the privacy charts. Text never uses them. */
export const CHART_COLORS = { logOnly: '#5f7a99', redacted: '#3b9fd6', blocked: '#e0607a' } as const;

export type ChartAction = 'logOnly' | 'redacted' | 'blocked';

/** Bottom to top. The tooltip and the table list them the other way round (Blocked first). */
export const STACK_ORDER: readonly ChartAction[] = ['logOnly', 'redacted', 'blocked'];

export const ACTION_LABELS: Record<ChartAction, string> = {
  logOnly: 'Log only',
  redacted: 'Redacted',
  blocked: 'Blocked'
};

export const CHART_WIDTH = 560;
export const CHART_HEIGHT = 200;
const PAD = { left: 36, right: 4, top: 8, bottom: 24 };
/** Surface gap between two stacked segments, in px of the viewBox. */
export const SEGMENT_GAP = 2;
/** Smallest drawn segment so a tiny count next to a huge day stays visible. */
export const MIN_SEGMENT = 2;
const MAX_BAR_WIDTH = 44;
const MAX_X_LABELS = 8;
/** Room one x label needs in px (about "Dec 22" at 12px plus air). */
const LABEL_SLOT = 56;
export const MIN_CHART_WIDTH = 240;
const STEPS = [1, 2, 5];

export interface NiceScale {
  /** Top of the y axis. Always a multiple of `step`. */
  top: number;
  step: number;
  /** Gridline values from 0 to `top`. */
  ticks: number[];
}

/** Round the data max up to a whole-number axis with at most 4 steps and at least 2. */
export function niceScale(max: number): NiceScale {
  const safe = Number.isFinite(max) && max > 0 ? Math.ceil(max) : 0;
  let step = 1;
  for (let power = 1; ; power *= 10) {
    const found = STEPS.map((s) => s * power).find((s) => Math.ceil(safe / s) <= 4);
    if (found) {
      step = found;
      break;
    }
  }
  // Keep the first candidate that fits, but never fewer than 2 steps (so 3 gridlines).
  const steps = Math.max(2, Math.ceil(safe / step));
  const top = steps * step;
  return { top, step, ticks: Array.from({ length: steps + 1 }, (_, i) => i * step) };
}

/**
 * Indexes of the x labels to draw. Counts up to 8 label every day. Longer windows label every
 * Nth day, counted back from the last day so the newest day always has a label.
 */
export function labelIndexes(count: number, maxLabels = MAX_X_LABELS): number[] {
  if (count <= 0) return [];
  const step = Math.max(1, Math.ceil(count / maxLabels));
  const out: number[] = [];
  for (let i = 0; i < count; i += 1) {
    if ((count - 1 - i) % step === 0) out.push(i);
  }
  return out;
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** "2026-12-22" -> "Dec 22". Anything else is returned as given. */
export function formatDay(day: string): string {
  const m = /^\d{4}-(\d{2})-(\d{2})$/.exec(day);
  const month = m ? MONTHS[Number(m[1]) - 1] : undefined;
  return m && month ? `${month} ${Number(m[2])}` : day;
}

export interface ChartSegment {
  action: ChartAction;
  value: number;
  y: number;
  height: number;
  /** True for the topmost segment: its top corners are rounded. */
  top: boolean;
}

export interface ChartBar {
  day: string;
  split: Split;
  /** Left edge of the bar and of the full-height hover slot. */
  x: number;
  width: number;
  slotX: number;
  slotWidth: number;
  segments: ChartSegment[];
}

export interface ChartTick {
  value: number;
  y: number;
}

export interface ChartLabel {
  x: number;
  text: string;
}

export interface ChartModel {
  width: number;
  height: number;
  plot: { left: number; right: number; top: number; bottom: number };
  scale: NiceScale;
  ticks: ChartTick[];
  bars: ChartBar[];
  labels: ChartLabel[];
}

/** Everything the SVG needs, in viewBox units. A day with no findings still keeps its slot. */
export function buildDailyChart(days: readonly DayRow[], width = CHART_WIDTH): ChartModel {
  const chartWidth = Math.max(MIN_CHART_WIDTH, Math.round(width));
  const left = PAD.left;
  const right = chartWidth - PAD.right;
  const bottom = CHART_HEIGHT - PAD.bottom;
  const plotHeight = bottom - PAD.top;
  const max = days.reduce((m, d) => Math.max(m, d.split.total), 0);
  const scale = niceScale(max);
  const perUnit = plotHeight / scale.top;
  const slotWidth = days.length > 0 ? (right - left) / days.length : 0;
  const barWidth = Math.min(MAX_BAR_WIDTH, Math.max(1, slotWidth * 0.7));

  const bars = days.map((d, i): ChartBar => {
    const slotX = left + i * slotWidth;
    const x = slotX + (slotWidth - barWidth) / 2;
    const segments: ChartSegment[] = [];
    let base = bottom;
    for (const action of STACK_ORDER) {
      const value = d.split[action];
      if (value <= 0) continue;
      const full = Math.max(MIN_SEGMENT, value * perUnit);
      const drawn = Math.max(1, full - (segments.length > 0 ? SEGMENT_GAP : 0));
      segments.push({ action, value, y: base - full, height: drawn, top: false });
      base -= full;
    }
    if (segments.length > 0) segments[segments.length - 1].top = true;
    return { day: d.day, split: d.split, x, width: barWidth, slotX, slotWidth, segments };
  });

  return {
    width: chartWidth,
    height: CHART_HEIGHT,
    plot: { left, right, top: PAD.top, bottom },
    scale,
    ticks: scale.ticks.map((value) => ({ value, y: bottom - value * perUnit })),
    bars,
    labels: labelIndexes(days.length, Math.min(MAX_X_LABELS, Math.max(2, Math.floor((right - left) / LABEL_SLOT)))).map((i) => ({
      x: bars[i].x + bars[i].width / 2,
      text: formatDay(days[i].day)
    }))
  };
}

/** Path of a segment with rounded top corners. Radius never exceeds half the width or the height. */
export function roundedTopPath(x: number, y: number, width: number, height: number, radius = 4): string {
  const r = Math.max(0, Math.min(radius, width / 2, height));
  const b = y + height;
  return `M${x},${b} V${y + r} q0,${-r} ${r},${-r} H${x + width - r} q${r},0 ${r},${r} V${b} Z`;
}
