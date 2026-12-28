import { untrack } from 'svelte';
import {
  addRuleActionRow,
  mergeDraftsOnReload,
  categoriesForMode,
  buildDraftPayload,
  cancelModeChange,
  controlErrorFromServer,
  clonePrivacyCategories,
  countUnsavedChanges,
  defaultPrivacyFirewall,
  draftsFromSaved,
  effectivePrivacyPreset,
  getModeChangeCopy,
  isGuardFailure,
  isPrivacyAction,
  isPrivacyMode,
  recommendedPrivacyPreset,
  removeRuleActionRow,
  requestModeChange,
  ruleIdFromServerError,
  updateRuleActionRow,
  validateCustomRuleList,
  validateRuleActionRows,
  type ModeChangeDialogState,
  type PrivacyControls,
  type PrivacyCategories,
  type PrivacyCategory,
  type PrivacyCustomRule,
  type PrivacyFirewallConfig,
  type PrivacyGuardFailure,
  type RuleActionProblem,
  type RuleActionRow
} from '../logic/privacy-pure';

import { createNerDraft } from '../../privacy/state/ner-draft.svelte';
import {
  PRIVACY_WRITE_BLOCKED_NOTICE,
  shouldResetDraftAfterSave,
  type PrivacyWriteResult
} from '../logic/privacy-write-lock';

export interface PrivacyCardDeps {
  initialValues: () => PrivacyFirewallConfig;
  /** True while the mode change save runs. Guards the mode dialog only. */
  busy: () => boolean;
  /** True while any privacyFirewall write is pending. Blocks Confirm, with a visible reason. */
  writeLocked: () => boolean;
  errorMsg: () => string;
  onsave: (
    config: PrivacyFirewallConfig,
    key?: 'save:privacy' | 'mode:privacy'
  ) => Promise<PrivacyWriteResult>;
}

/**
 * Draft state and actions for PrivacyFirewallCard.
 * Call it during component init: it registers an $effect that resets drafts
 * whenever the saved values change.
 */
export function createPrivacyCardState(deps: PrivacyCardDeps) {
  let draftCategories = $state<PrivacyCategories>(defaultPrivacyFirewall().categories);
  let modeDialog = $state<ModeChangeDialogState>({
    open: false,
    currentMode: 'log_only',
    pendingMode: null
  });
  let pendingCategories = $state<PrivacyCategories | null>(null);
  let presetNotice = $state('');
  let modeDialogNotice = $state('');
  let draftRules = $state<PrivacyCustomRule[]>([]);
  let rulesError = $state('');
  let rulesErrorId = $state<string | null>(null);
  let draftControls = $state<PrivacyControls>({
    disabledRules: [],
    allowlist: { literals: [], regex: [] }
  });
  let draftActionRows = $state<RuleActionRow[]>([]);
  let actionProblem = $state<RuleActionProblem | null>(null);
  let draftGuard = $state<PrivacyGuardFailure>('fail_closed');
  const nerDraft = createNerDraft();

  /** Put every draft back to the given saved values and clear draft errors. */
  function loadDrafts(saved: PrivacyFirewallConfig) {
    const drafts = draftsFromSaved(saved);
    draftCategories = drafts.categories;
    draftRules = drafts.rules;
    draftControls = drafts.controls;
    draftActionRows = drafts.actionRows;
    draftGuard = drafts.guard;
    nerDraft.reset(saved.ner);
    actionProblem = null;
    rulesError = '';
    rulesErrorId = null;
  }

  // Last saved policy the drafts were loaded or merged against. Not reactive on purpose.
  let baseline: PrivacyFirewallConfig | null = null;

  /** Reload: groups the user did not edit follow the new saved policy, edited groups stay. */
  function mergeDrafts(saved: PrivacyFirewallConfig, previous: PrivacyFirewallConfig) {
    const merged = mergeDraftsOnReload(previous, saved, {
      categories: draftCategories,
      rules: draftRules,
      controls: draftControls,
      actionRows: draftActionRows,
      guard: draftGuard
    });
    if (merged.rules !== draftRules) {
      rulesError = '';
      rulesErrorId = null;
    }
    if (merged.actionRows !== draftActionRows) actionProblem = null;
    draftCategories = merged.categories;
    draftRules = merged.rules;
    draftControls = merged.controls;
    draftActionRows = merged.actionRows;
    draftGuard = merged.guard;
    nerDraft.merge(previous.ner, saved.ner);
  }

  $effect(() => {
    const initialValues = deps.initialValues();
    untrack(() => {
      const previous = baseline;
      baseline = initialValues;
      if (previous === null) {
        loadDrafts(initialValues);
      } else {
        mergeDrafts(initialValues, previous);
        // Keep an open dialog and its notices unless the saved mode itself changed.
        if (previous.mode === initialValues.mode) return;
      }
      modeDialog = {
        open: false,
        currentMode: initialValues.mode,
        pendingMode: null
      };
      pendingCategories = null;
      presetNotice = '';
      modeDialogNotice = '';
    });
  });

  let dialogCopy = $derived(modeDialog.pendingMode ? getModeChangeCopy(modeDialog.pendingMode) : null);
  // The server error names the rule it rejected, so show it under that rule.
  let serverRuleId = $derived(ruleIdFromServerError(deps.errorMsg()));
  let shownRuleId = $derived(rulesErrorId ?? serverRuleId);
  let shownRuleError = $derived(rulesError || (serverRuleId ? deps.errorMsg() : ''));

  let controlError = $derived(controlErrorFromServer(deps.errorMsg()));

  function buildPayload(mode: PrivacyFirewallConfig['mode'], categories: PrivacyCategories) {
    return buildDraftPayload(mode, categories, {
      rules: draftRules,
      controls: draftControls,
      actionRows: draftActionRows,
      guard: draftGuard,
      ner: nerDraft.value
    });
  }

  let unsavedCount = $derived(
    countUnsavedChanges(
      deps.initialValues(),
      buildPayload(deps.initialValues().mode, draftCategories)
    )
  );

  function handleActionRowsChange(next: RuleActionRow[]) {
    presetNotice = '';
    actionProblem = null;
    draftActionRows = next;
  }

  function addActionRow() {
    handleActionRowsChange(addRuleActionRow(draftActionRows));
  }

  function removeActionRow(index: number) {
    handleActionRowsChange(removeRuleActionRow(draftActionRows, index));
  }

  function updateActionRow(index: number, patch: Partial<RuleActionRow>) {
    handleActionRowsChange(updateRuleActionRow(draftActionRows, index, patch));
  }

  function setGuardFailure(value: string) {
    if (!isGuardFailure(value)) return;
    presetNotice = '';
    draftGuard = value;
  }

  function discardChanges() {
    loadDrafts(deps.initialValues());
    presetNotice = '';
  }

  function handleControlsChange(next: PrivacyControls) {
    presetNotice = '';
    draftControls = next;
  }

  function checkRules(): boolean {
    const problem = validateCustomRuleList(draftRules);
    rulesError = problem?.message ?? '';
    rulesErrorId = problem?.ruleId ?? null;
    actionProblem = validateRuleActionRows(draftActionRows);
    return problem === null && actionProblem === null;
  }

  function handleRulesChange(next: PrivacyCustomRule[]) {
    presetNotice = '';
    rulesError = '';
    rulesErrorId = null;
    draftRules = next;
  }

  /** A preset card was chosen. The mode only changes after the dialog is confirmed. */
  function selectMode(raw: string) {
    const saved = deps.initialValues();
    if (!isPrivacyMode(raw) || effectivePrivacyPreset(saved.mode, saved.categories) === raw) return;
    // A card is a preset: every category takes its action (off keeps them).
    pendingCategories = categoriesForMode(raw, draftCategories);
    modeDialogNotice = '';
    modeDialog = { open: true, currentMode: saved.mode, pendingMode: raw };
  }

  function closeModeDialog() {
    if (deps.busy()) return;
    modeDialog = cancelModeChange(modeDialog);
    pendingCategories = null;
  }

  async function confirmModeChange() {
    if (!modeDialog.pendingMode || deps.busy()) return;
    if (deps.writeLocked()) {
      modeDialogNotice = PRIVACY_WRITE_BLOCKED_NOTICE;
      return;
    }
    const nextMode = modeDialog.pendingMode;
    if (!checkRules()) {
      modeDialog = cancelModeChange(modeDialog);
      pendingCategories = null;
      return;
    }
    const categories = clonePrivacyCategories(pendingCategories ?? draftCategories);
    const payload = buildPayload(nextMode, categories);
    const result = await deps.onsave(payload, 'mode:privacy');
    if (result === 'blocked') {
      // Never started: keep the dialog and drafts, and tell the user why.
      modeDialogNotice = PRIVACY_WRITE_BLOCKED_NOTICE;
      return;
    }
    if (shouldResetDraftAfterSave(result)) {
      // Restore the old saved values so the error message pairs with the active state.
      draftCategories = clonePrivacyCategories(deps.initialValues().categories);
    }
    modeDialog = cancelModeChange(modeDialog);
    pendingCategories = null;
    presetNotice = '';
    modeDialogNotice = '';
  }

  function updateCategory(category: PrivacyCategory, value: string) {
    if (!isPrivacyAction(value)) return;
    presetNotice = '';
    draftCategories = {
      ...draftCategories,
      [category]: value
    };
  }

  function applyRecommendedPreset() {
    const initialValues = deps.initialValues();
    const preset = recommendedPrivacyPreset(initialValues.mode);
    if (initialValues.mode === 'off') {
      pendingCategories = clonePrivacyCategories(preset.categories);
      modeDialog = requestModeChange(initialValues.mode, preset.mode);
      return;
    }
    draftCategories = clonePrivacyCategories(preset.categories);
    presetNotice = 'Recommended preset applied. Save to keep these changes.';
  }

  async function handleSaveCategories(event: SubmitEvent) {
    event.preventDefault();
    presetNotice = '';
    if (!checkRules()) return;
    const initialValues = deps.initialValues();
    const payload = buildPayload(initialValues.mode, draftCategories);
    const result = await deps.onsave(payload);
    if (result === 'blocked') {
      presetNotice = PRIVACY_WRITE_BLOCKED_NOTICE;
    } else if (shouldResetDraftAfterSave(result)) {
      draftCategories = clonePrivacyCategories(initialValues.categories);
    }
  }

  return {
    get draftCategories() { return draftCategories; },
    get draftActionRows() { return draftActionRows; },
    get actionProblem() { return actionProblem; },
    get draftGuard() { return draftGuard; },
    get unsavedCount() { return unsavedCount; },
    get draftControls() { return draftControls; },
    get controlError() { return controlError; },
    get draftRules() { return draftRules; },
    get modeDialogOpen() { return modeDialog.open; },
    get modeDialogNotice() { return modeDialogNotice; },
    get presetNotice() { return presetNotice; },
    get rulesError() { return rulesError; },
    get rulesErrorId() { return rulesErrorId; },
    get dialogCopy() { return dialogCopy; },
    get shownRuleId() { return shownRuleId; },
    get shownRuleError() { return shownRuleError; },
    nerDraft,
    addActionRow,
    removeActionRow,
    updateActionRow,
    setGuardFailure,
    discardChanges,
    handleRulesChange,
    handleControlsChange,
    selectMode,
    closeModeDialog,
    confirmModeChange,
    updateCategory,
    applyRecommendedPreset,
    handleSaveCategories
  };
}
