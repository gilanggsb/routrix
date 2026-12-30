import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner.ts';
import {
  deletePricingOverride,
  fetchUsageAll,
  fetchUsageHistory,
  fetchUsageSummary,
  patchPricingRates,
  type PricingRate,
  type UsagePeriod
} from '../services/usage-api.ts';

export * from './usage-pure.ts';

/** Clamp a page to server-provided pagination bounds, including an empty result. */
export function clampUsagePage(page: number, totalPages: number): number {
  if (totalPages < 1) return 1;
  return Math.min(Math.max(page, 1), totalPages);
}

/** Load the initial dashboard payload while preserving partial API results. */
export function loadUsageData(period: UsagePeriod = 'all', page = 1) {
  return fetchUsageAll(period, page);
}

export function loadUsageSummary(period: UsagePeriod) {
  return fetchUsageSummary(period);
}

export function loadUsageHistory(period: UsagePeriod, page: number, pageSize = 10) {
  return fetchUsageHistory(period, page, pageSize);
}

/** Pending key for saving a pricing override. */
export const SAVE_PRICING_KEY = 'save:pricing';

/** Save or update a per-1M-token pricing override and refresh usage/pricing state on success. */
export function savePricingAction(
  ui: ActionState,
  model: string,
  rate: PricingRate,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, SAVE_PRICING_KEY, () => patchPricingRates({ [model]: rate }), {
    successNotice: `Saved pricing override for "${model}".`,
    onSuccess
  });
}

/** Delete a custom pricing override (reverting to built-in default if present) and refresh. */
export function resetPricingAction(
  ui: ActionState,
  model: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, `reset:pricing:${model}`, () => deletePricingOverride(model), {
    successNotice: `Reset pricing override for "${model}".`,
    onSuccess
  });
}
