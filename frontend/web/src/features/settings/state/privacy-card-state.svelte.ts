import { untrack } from 'svelte';
import {
  mergeDraftsOnReload,
  categoriesForMode,
  buildDraftPayload,
  controlErrorFromServer,
  clonePrivacyCategories,
  countUnsavedChanges,
  defaultPrivacyFirewall,
  draftsFromSaved,
  isGuardFailure,
  isPrivacyAction,
  isPrivacyMode,
  recommendedPrivacyPreset,
  ruleIdFromServerError,
  validateCustomRuleList,
  validateRuleActionRows,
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
import { createModeDraft } from '../../privacy/state/mode-draft.svelte';
import { buildChangeList } from '../../privacy/logic/privacy-change-list';
import { applyRuleChoice, type RuleChoice } from '../../privacy/logic/rules-table';
import {
  PRIVACY_WRITE_BLOCKED_NOTICE,
  type PrivacyWriteResult
} from '../logic/privacy-write-lock';

export interface PrivacyCardDeps {
  initialValues: () => PrivacyFirewallConfig;
  /** True while the save runs. Guards the mode dialog. */
  busy: () => boolean;
  /** True while any privacyFirewall write is pending. Blocks Confirm, with a visible reason. */
  writeLocked: () => boolean;
  errorMsg: () => string;
  onsave: (config: PrivacyFirewallConfig) => Promise<PrivacyWriteResult>;
}

/**
 * Draft state and actions for PrivacyFirewallCard.
 * Call it during component init: it registers an $effect that resets drafts
 * whenever the saved values change.
 */
export function createPrivacyCardState(deps: PrivacyCardDeps) {
  let draftCategories = $state<PrivacyCategories>(defaultPrivacyFirewall().categories);
  let presetNotice = $state('');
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
  const modeDraft = createModeDraft();

  /** Put every draft back to the given saved values and clear draft errors. */
  function loadDrafts(saved: PrivacyFirewallConfig) {
    const drafts = draftsFromSaved(saved);
    draftCategories = drafts.categories;
    draftRules = drafts.rules;
    draftControls = drafts.controls;
    draftActionRows = drafts.actionRows;
    draftGuard = drafts.guard;
    nerDraft.reset(saved.ner);
    modeDraft.reset();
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
        // Keep a picked mode and its dialog unless the saved mode itself changed.
        if (previous.mode === initialValues.mode) return;
      }
      modeDraft.reset();
      presetNotice = '';
    });
  });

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

  // The draft as a policy, without a picked mode: the Save bar counts the mode on its own.
  let draftPolicy = $derived(buildPayload(deps.initialValues().mode, draftCategories));
  let unsavedCount = $derived(
    countUnsavedChanges(deps.initialValues(), draftPolicy) + (modeDraft.choice ? 1 : 0)
  );
  let changeList = $derived(
    buildChangeList(deps.initialValues(), draftPolicy, modeDraft.choice?.mode ?? null)
  );

  /** Set one rule from the Rules table: Off, its own action, or back to its type. */
  function setRuleChoice(key: string, choice: RuleChoice) {
    const next = applyRuleChoice(draftControls, draftActionRows, key, choice);
    presetNotice = '';
    actionProblem = null;
    draftControls = next.controls;
    draftActionRows = next.rows;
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

  /** A preset card was chosen. It is a draft: the dialog opens when the Save bar saves. */
  function selectMode(raw: string) {
    if (!isPrivacyMode(raw)) return;
    presetNotice = '';
    modeDraft.pick(raw, deps.initialValues());
  }

  function closeModeDialog() {
    if (deps.busy()) return;
    modeDraft.closeDialog();
  }

  /** The categories the picked mode saves: a card sets every one, "recommended" keeps the draft. */
  function categoriesToSave(): PrivacyCategories {
    const choice = modeDraft.choice;
    if (!choice || choice.keepCategories) return clonePrivacyCategories(draftCategories);
    return categoriesForMode(choice.mode, draftCategories);
  }

  async function saveDrafts(): Promise<'saved' | 'failed' | 'blocked'> {
    const saved = deps.initialValues();
    const payload = buildPayload(modeDraft.choice?.mode ?? saved.mode, categoriesToSave());
    const result = await deps.onsave(payload);
    // A failed or blocked save keeps every draft so the user can fix and retry.
    if (result === 'saved') modeDraft.reset();
    return result;
  }

  async function confirmModeChange() {
    if (!modeDraft.choice || deps.busy()) return;
    if (deps.writeLocked()) {
      modeDraft.notice = PRIVACY_WRITE_BLOCKED_NOTICE;
      return;
    }
    if (!checkRules()) {
      modeDraft.closeDialog();
      return;
    }
    const result = await saveDrafts();
    if (result === 'blocked') {
      // Never started: keep the dialog and drafts, and tell the user why.
      modeDraft.notice = PRIVACY_WRITE_BLOCKED_NOTICE;
      return;
    }
    modeDraft.closeDialog();
    presetNotice = '';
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
    draftCategories = clonePrivacyCategories(preset.categories);
    if (initialValues.mode === 'off') {
      modeDraft.pickWithCategories(preset.mode);
      presetNotice = '';
      return;
    }
    presetNotice = 'Recommended preset applied. Save to keep these changes.';
  }

  async function handleSaveCategories(event: SubmitEvent) {
    event.preventDefault();
    presetNotice = '';
    if (!checkRules()) return;
    // A picked mode asks first. Confirm saves every draft in one request.
    if (modeDraft.choice) {
      modeDraft.openDialog();
      return;
    }
    const result = await saveDrafts();
    if (result === 'blocked') presetNotice = PRIVACY_WRITE_BLOCKED_NOTICE;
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
    get changeList() { return changeList; },
    get pickedMode() { return modeDraft.choice?.mode ?? null; },
    get modeDialogOpen() { return modeDraft.dialogOpen; },
    get modeDialogNotice() { return modeDraft.notice; },
    get presetNotice() { return presetNotice; },
    get rulesError() { return rulesError; },
    get rulesErrorId() { return rulesErrorId; },
    get dialogCopy() { return modeDraft.copy; },
    get shownRuleId() { return shownRuleId; },
    get shownRuleError() { return shownRuleError; },
    nerDraft,
    setRuleChoice,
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
