import type { PrivacyNerThresholds } from '../../settings/logic/privacy-types.ts';

/**
 * Valid confidence threshold range for NER labels.
 * Server floor is 0.1 (apps/server/src/features/privacy/ner/config.rs MIN_MILLI = 100);
 * UI caps at 0.95 so a threshold cannot silently disable a label.
 */
export const NER_THRESHOLD_MIN = 0.1;
export const NER_THRESHOLD_MAX = 0.95;

export interface NerThresholdErrors {
  person: string;
  address: string;
}

export type ThresholdParseResult =
  | { ok: true; value: number }
  | { ok: false; error: string };

export type ThresholdsValidationResult =
  | { valid: true; value: PrivacyNerThresholds; errors: NerThresholdErrors }
  | { valid: false; errors: NerThresholdErrors };

const RANGE_ERROR = `Enter a number from ${NER_THRESHOLD_MIN.toFixed(2)} to ${NER_THRESHOLD_MAX.toFixed(2)}.`;

/** Parse and validate one threshold input string. Rounds to thousandths like the server. */
export function parseThreshold(raw: string): ThresholdParseResult {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, error: RANGE_ERROR };
  const parsed = Number(trimmed);
  if (!Number.isFinite(parsed)) return { ok: false, error: RANGE_ERROR };
  const rounded = Math.round(parsed * 1000) / 1000;
  if (rounded < NER_THRESHOLD_MIN || rounded > NER_THRESHOLD_MAX) {
    return { ok: false, error: RANGE_ERROR };
  }
  return { ok: true, value: rounded };
}

/** Validate both person and address threshold inputs together. */
export function validateNerThresholds(
  personRaw: string,
  addressRaw: string
): ThresholdsValidationResult {
  const person = parseThreshold(personRaw);
  const address = parseThreshold(addressRaw);
  const errors: NerThresholdErrors = {
    person: person.ok ? '' : person.error,
    address: address.ok ? '' : address.error
  };
  if (!person.ok || !address.ok) {
    return { valid: false, errors };
  }
  return {
    valid: true,
    value: { person: person.value, address: address.value },
    errors
  };
}

/** Format a numeric threshold cleanly for an input control (e.g. 0.5, 0.3, 0.45). */
export function formatThresholdInput(value: number): string {
  if (!Number.isFinite(value)) return '0.5';
  return String(Math.round(value * 1000) / 1000);
}

/**
 * Whether the threshold inputs should reset to the saved values. Only when the saved
 * numbers changed, and never over an edit the user has not saved.
 */
export function shouldResetThresholdDrafts(
  previous: PrivacyNerThresholds | null,
  next: PrivacyNerThresholds,
  dirty: boolean
): boolean {
  if (previous === null) return true;
  if (previous.person === next.person && previous.address === next.address) return false;
  return !dirty;
}

/** True when either draft string differs from the saved numeric thresholds. */
export function thresholdsChanged(
  saved: PrivacyNerThresholds,
  personRaw: string,
  addressRaw: string
): boolean {
  const person = parseThreshold(personRaw);
  const address = parseThreshold(addressRaw);
  if (!person.ok || !address.ok) return true;
  return (
    Math.round(person.value * 1000) !== Math.round(saved.person * 1000) ||
    Math.round(address.value * 1000) !== Math.round(saved.address * 1000)
  );
}
