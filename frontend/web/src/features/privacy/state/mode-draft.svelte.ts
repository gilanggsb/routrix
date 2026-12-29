import {
  effectivePrivacyPreset,
  getModeChangeCopy,
  type PrivacyFirewallConfig,
  type PrivacyMode
} from '../../settings/logic/privacy-pure';

/** A mode picked on the Mode card. `keepCategories` is true when the categories are already drafted. */
export interface ModeChoice {
  mode: PrivacyMode;
  keepCategories: boolean;
}

/**
 * The mode picked on the Mode card is a draft, like every other edit. The confirm dialog
 * opens when the Save bar saves, not when the card is clicked.
 */
export function createModeDraft() {
  let choice = $state<ModeChoice | null>(null);
  let dialogOpen = $state(false);
  let notice = $state('');

  return {
    get choice() {
      return choice;
    },
    get dialogOpen() {
      return dialogOpen;
    },
    get notice() {
      return notice;
    },
    set notice(value: string) {
      notice = value;
    },
    get copy() {
      return dialogOpen && choice ? getModeChangeCopy(choice.mode) : null;
    },
    /** A card was chosen. Choosing what the saved policy already does clears the draft. */
    pick(mode: PrivacyMode, saved: PrivacyFirewallConfig) {
      const same = effectivePrivacyPreset(saved.mode, saved.categories) === mode;
      choice = same ? null : { mode, keepCategories: false };
    },
    /** The mode comes with categories that are already in the draft. */
    pickWithCategories(mode: PrivacyMode) {
      choice = { mode, keepCategories: true };
    },
    openDialog() {
      notice = '';
      dialogOpen = choice !== null;
    },
    closeDialog() {
      dialogOpen = false;
    },
    /** Back to nothing picked: after a save, a discard or a changed saved mode. */
    reset() {
      choice = null;
      dialogOpen = false;
      notice = '';
    }
  };
}
