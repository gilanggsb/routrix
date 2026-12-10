import type { RequestDetailItem, UsageStatsResponse } from '../../../lib/api-client';

export interface PricingRateEntry {
  model: string;
  input: number;
  output: number;
  overridden: boolean;
}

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

/** Build sorted pricing table entries marking user-overridden models. */
export function buildPricingEntries(
  rates: Record<string, { input: number; output: number }>,
  overrides: Record<string, { input: number; output: number }>
): PricingRateEntry[] {
  return Object.entries(rates)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([model, rate]) => ({
      model,
      input: rate.input,
      output: rate.output,
      overridden: Object.prototype.hasOwnProperty.call(overrides, model)
    }));
}

/** Parse and validate a pricing rate edit payload; returns null on invalid input. */
export function parsePricingDraft(
  model: string,
  inputText: string,
  outputText: string
): { model: string; input: number; output: number } | null {
  const trimmedModel = model.trim();
  const input = Number(inputText);
  const output = Number(outputText);
  if (!trimmedModel || !Number.isFinite(input) || !Number.isFinite(output) || input < 0 || output < 0) {
    return null;
  }
  return { model: trimmedModel, input, output };
}
