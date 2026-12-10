import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner';
import {
  deletePricingOverride,
  fetchUsageAll,
  patchPricingRates,
  type PricingRate
} from '../services/usage-api';

export * from './usage-pure';

/** Load usage summary statistics, history rows, sanitized request details, and pricing rates. */
export function loadUsageData() {
  return fetchUsageAll();
}

/** Save or update a per-1M-token pricing override and refresh usage/pricing state on success. */
export function savePricingAction(
  ui: ActionState,
  model: string,
  rate: PricingRate,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => patchPricingRates({ [model]: rate }), {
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
  return runApiAction(ui, () => deletePricingOverride(model), {
    successNotice: `Reset pricing override for "${model}".`,
    onSuccess
  });
}
