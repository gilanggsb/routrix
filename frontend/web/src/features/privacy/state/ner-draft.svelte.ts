import {
  clonePrivacyNer,
  type PrivacyNerConfig
} from '../../settings/logic/privacy-pure';
import { presetThresholds, sameNerConfig, type SensitivityPreset } from '../logic/privacy-summary';

/**
 * Draft of the NER settings (on or off, sensitivity, memory). The Save bar saves it with
 * the rest of the policy. Idle unload is not edited here: its saved value is kept as is.
 */
export function createNerDraft() {
  let value = $state<PrivacyNerConfig>(clonePrivacyNer());

  return {
    get value() {
      return value;
    },
    /** Put the draft back to the saved settings. */
    reset(saved?: PrivacyNerConfig) {
      value = clonePrivacyNer(saved);
    },
    /** The saved settings reloaded. An edited draft stays, an untouched one follows. */
    merge(previous: PrivacyNerConfig | undefined, next: PrivacyNerConfig | undefined) {
      if (sameNerConfig(value, clonePrivacyNer(previous))) value = clonePrivacyNer(next);
    },
    setEnabled(enabled: boolean) {
      value = { ...value, enabled };
    },
    setPreset(preset: SensitivityPreset) {
      value = { ...value, thresholds: presetThresholds(preset) };
    },
    setConcurrency(concurrency: number) {
      value = clonePrivacyNer({ ...value, concurrency });
    }
  };
}
