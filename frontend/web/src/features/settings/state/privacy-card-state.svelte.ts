import {
  buildPrivacyFirewallPatch,
  cancelModeChange,
  cloneControls,
  controlErrorFromServer,
  cloneCustomRules,
  clonePrivacyCategories,
  defaultPrivacyFirewall,
  getModeChangeCopy,
  isPrivacyAction,
  isPrivacyMode,
  recommendedPrivacyPreset,
  requestModeChange,
  ruleIdFromServerError,
  shouldShowPrivacyWarning,
  validateCustomRuleList,
  type ModeChangeDialogState,
  type PrivacyControls,
  type PrivacyCategories,
  type PrivacyCategory,
  type PrivacyCustomRule,
  type PrivacyFirewallConfig
} from '../logic/privacy-pure';

export interface PrivacyCardDeps {
  initialValues: () => PrivacyFirewallConfig;
  busy: () => boolean;
  errorMsg: () => string;
  onsave: (config: PrivacyFirewallConfig) => Promise<boolean>;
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
  let draftRules = $state<PrivacyCustomRule[]>([]);
  let rulesError = $state('');
  let rulesErrorId = $state<string | null>(null);
  let draftControls = $state<PrivacyControls>({
    disabledRules: [],
    allowlist: { literals: [], regex: [] }
  });

  $effect(() => {
    const initialValues = deps.initialValues();
    draftCategories = clonePrivacyCategories(initialValues.categories);
    draftRules = cloneCustomRules(initialValues.customRules);
    draftControls = cloneControls(initialValues);
    rulesError = '';
    rulesErrorId = null;
    modeDialog = {
      open: false,
      currentMode: initialValues.mode,
      pendingMode: null
    };
    pendingCategories = null;
    presetNotice = '';
  });

  let showWarning = $derived(shouldShowPrivacyWarning(deps.initialValues().mode));
  let dialogCopy = $derived(modeDialog.pendingMode ? getModeChangeCopy(modeDialog.pendingMode) : null);
  // The server error names the rule it rejected, so show it under that rule.
  let serverRuleId = $derived(ruleIdFromServerError(deps.errorMsg()));
  let shownRuleId = $derived(rulesErrorId ?? serverRuleId);
  let shownRuleError = $derived(rulesError || (serverRuleId ? deps.errorMsg() : ''));

  let controlError = $derived(controlErrorFromServer(deps.errorMsg()));

  /** Payload for a save: the drafts, plus the stored rule actions that no UI edits yet. */
  function buildPayload(mode: PrivacyFirewallConfig['mode'], categories: PrivacyCategories) {
    return buildPrivacyFirewallPatch({
      mode,
      categories,
      customRules: draftRules,
      ...cloneControls(draftControls),
      ruleActions: deps.initialValues().ruleActions
    }).privacyFirewall;
  }

  function handleControlsChange(next: PrivacyControls) {
    presetNotice = '';
    draftControls = next;
  }

  function checkRules(): boolean {
    const problem = validateCustomRuleList(draftRules);
    rulesError = problem?.message ?? '';
    rulesErrorId = problem?.ruleId ?? null;
    return problem === null;
  }

  function handleRulesChange(next: PrivacyCustomRule[]) {
    presetNotice = '';
    rulesError = '';
    rulesErrorId = null;
    draftRules = next;
  }

  function handleModeSelectChange(event: Event) {
    const initialValues = deps.initialValues();
    const select = event.currentTarget as HTMLSelectElement;
    const raw = select.value;
    // Revert the native control immediately so the old mode stays visible until confirmed.
    select.value = initialValues.mode;
    if (!isPrivacyMode(raw) || raw === initialValues.mode) return;
    pendingCategories = null;
    modeDialog = requestModeChange(initialValues.mode, raw);
  }

  function closeModeDialog() {
    if (deps.busy()) return;
    modeDialog = cancelModeChange(modeDialog);
    pendingCategories = null;
  }

  async function confirmModeChange() {
    if (!modeDialog.pendingMode || deps.busy()) return;
    const nextMode = modeDialog.pendingMode;
    if (!checkRules()) {
      modeDialog = cancelModeChange(modeDialog);
      pendingCategories = null;
      return;
    }
    const categories = clonePrivacyCategories(pendingCategories ?? draftCategories);
    const payload = buildPayload(nextMode, categories);
    const ok = await deps.onsave(payload);
    if (!ok) {
      // Restore the old saved values so the error message pairs with the active state.
      draftCategories = clonePrivacyCategories(deps.initialValues().categories);
    }
    modeDialog = cancelModeChange(modeDialog);
    pendingCategories = null;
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
    const ok = await deps.onsave(payload);
    if (!ok) {
      draftCategories = clonePrivacyCategories(initialValues.categories);
    }
  }

  return {
    get draftCategories() {
      return draftCategories;
    },
    get draftControls() {
      return draftControls;
    },
    get controlError() {
      return controlError;
    },
    get draftRules() {
      return draftRules;
    },
    get modeDialogOpen() {
      return modeDialog.open;
    },
    get presetNotice() {
      return presetNotice;
    },
    get rulesError() {
      return rulesError;
    },
    get rulesErrorId() {
      return rulesErrorId;
    },
    get showWarning() {
      return showWarning;
    },
    get dialogCopy() {
      return dialogCopy;
    },
    get shownRuleId() {
      return shownRuleId;
    },
    get shownRuleError() {
      return shownRuleError;
    },
    handleRulesChange,
    handleControlsChange,
    handleModeSelectChange,
    closeModeDialog,
    confirmModeChange,
    updateCategory,
    applyRecommendedPreset,
    handleSaveCategories
  };
}
