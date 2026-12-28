import type { PrivacyNerConfig } from './privacy-types.ts';
import { asRecord } from './privacy-util.ts';

/** Threshold range, same as the NER UI. Server floor is 0.1 (ner/config.rs MIN_MILLI). */
const NER_SCORE_MIN = 0.1;
const NER_SCORE_MAX = 0.95;

/** Allowed idle unload minutes, same list as the server. */
export const NER_IDLE_UNLOAD_OPTIONS = [1, 3, 5, 15, 30, 60] as const;
export const NER_IDLE_UNLOAD_DEFAULT = 5;

/** Allowed parallel scans, same list as the server. */
export const NER_CONCURRENCY_OPTIONS = [1, 2] as const;
export const NER_CONCURRENCY_DEFAULT = 2;

function validConcurrency(value: unknown): value is number {
  return NER_CONCURRENCY_OPTIONS.some((n) => n === value);
}

function validIdleUnload(value: unknown): value is number {
  return NER_IDLE_UNLOAD_OPTIONS.some((minutes) => minutes === value);
}

/** Default NER config matching apps/server/src/features/privacy/ner/config.rs. */
export function defaultPrivacyNer(): PrivacyNerConfig {
  return {
    enabled: false,
    thresholds: { person: 0.5, address: 0.3 },
    idleUnloadMinutes: NER_IDLE_UNLOAD_DEFAULT,
    concurrency: NER_CONCURRENCY_DEFAULT
  };
}

function validNerScore(value: unknown): value is number {
  return (
    typeof value === 'number' &&
    Number.isFinite(value) &&
    value >= NER_SCORE_MIN &&
    value <= NER_SCORE_MAX
  );
}

/** Copy of NER settings, filling in defaults when omitted or out of range. */
export function clonePrivacyNer(ner?: PrivacyNerConfig): PrivacyNerConfig {
  const fallback = defaultPrivacyNer();
  if (!ner) return fallback;
  return {
    enabled: Boolean(ner.enabled),
    thresholds: {
      person: validNerScore(ner.thresholds?.person) ? ner.thresholds.person : fallback.thresholds.person,
      address: validNerScore(ner.thresholds?.address)
        ? ner.thresholds.address
        : fallback.thresholds.address
    },
    idleUnloadMinutes: validIdleUnload(ner.idleUnloadMinutes)
      ? ner.idleUnloadMinutes
      : fallback.idleUnloadMinutes,
    concurrency: validConcurrency(ner.concurrency) ? ner.concurrency : fallback.concurrency
  };
}

/** Reads `privacyFirewall.ner` from an untrusted settings value. */
export function extractPrivacyNer(raw: unknown): PrivacyNerConfig {
  const obj = asRecord(raw);
  if (!obj) return defaultPrivacyNer();
  return clonePrivacyNer({
    enabled: obj.enabled === true,
    thresholds: (asRecord(obj.thresholds) ?? {}) as unknown as PrivacyNerConfig['thresholds'],
    idleUnloadMinutes: obj.idleUnloadMinutes as number,
    concurrency: obj.concurrency as number
  });
}
