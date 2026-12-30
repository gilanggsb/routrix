import {
  clonePrivacyCategories,
  recommendedPrivacyPreset,
} from "./privacy-config.ts";
import { privacyModeLabel } from "./privacy-mode.ts";
import type { PrivacyCategories, PrivacyMode } from "./privacy-types.ts";
import { PRIVACY_CATEGORIES } from "./privacy-types.ts";

/**
 * What the policy really does. The saved mode is only the fallback for a missing
 * category, so the categories decide: the Recommended preset is saved as `log_only`
 * with redact and block categories, and must not be shown as "Log only".
 */
export type PrivacyPresetState = PrivacyMode | "recommended" | "custom";

/** Effective preset from the saved mode and categories. */
export function effectivePrivacyPreset(
  mode: PrivacyMode,
  categories: PrivacyCategories,
): PrivacyPresetState {
  if (mode === "off") return "off";
  const recommended = recommendedPrivacyPreset().categories;
  if (PRIVACY_CATEGORIES.every((c) => categories[c] === recommended[c]))
    return "recommended";
  const first = categories[PRIVACY_CATEGORIES[0]];
  if (PRIVACY_CATEGORIES.every((c) => categories[c] === first)) return first;
  return "custom";
}

/** Label for the badge and summaries. */
export function privacyPresetLabel(state: PrivacyPresetState): string {
  if (state === "recommended") return "Recommended";
  if (state === "custom") return "Custom";
  return privacyModeLabel(state);
}

/** Categories a mode card applies: every category takes the mode's action. Off keeps them. */
export function categoriesForMode(
  mode: PrivacyMode,
  current: PrivacyCategories,
): PrivacyCategories {
  if (mode === "off") return clonePrivacyCategories(current);
  const next = clonePrivacyCategories(current);
  for (const category of PRIVACY_CATEGORIES) next[category] = mode;
  return next;
}
