<script lang="ts">
  import { Save, Sparkles } from '@lucide/svelte';
  import CustomRulesEditor from './CustomRulesEditor.svelte';
  import PrivacyCategoryGrid from './PrivacyCategoryGrid.svelte';
  import PrivacyFirewallHeader from './PrivacyFirewallHeader.svelte';
  import PrivacyModeChangeDialog from './PrivacyModeChangeDialog.svelte';
  import PrivacyTestText from './PrivacyTestText.svelte';
  import {
    buildPrivacyFirewallPatch,
    cancelModeChange,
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
    type PrivacyCategories,
    type PrivacyCategory,
    type PrivacyCustomRule,
    type PrivacyFirewallConfig
  } from '../logic/privacy-pure';

  interface Props {
    initialValues: PrivacyFirewallConfig;
    loading: boolean;
    busy: boolean;
    errorMsg: string;
    onsave: (config: PrivacyFirewallConfig) => Promise<boolean>;
  }

  let { initialValues, loading, busy, errorMsg, onsave }: Props = $props();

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

  $effect(() => {
    draftCategories = clonePrivacyCategories(initialValues.categories);
    draftRules = cloneCustomRules(initialValues.customRules);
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

  let showWarning = $derived(shouldShowPrivacyWarning(initialValues.mode));
  let dialogCopy = $derived(modeDialog.pendingMode ? getModeChangeCopy(modeDialog.pendingMode) : null);
  // The server error names the rule it rejected, so show it under that rule.
  let serverRuleId = $derived(ruleIdFromServerError(errorMsg));
  let shownRuleId = $derived(rulesErrorId ?? serverRuleId);
  let shownRuleError = $derived(rulesError || (serverRuleId ? errorMsg : ''));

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
    const select = event.currentTarget as HTMLSelectElement;
    const raw = select.value;
    // Revert the native control immediately so the old mode stays visible until confirmed.
    select.value = initialValues.mode;
    if (!isPrivacyMode(raw) || raw === initialValues.mode) return;
    pendingCategories = null;
    modeDialog = requestModeChange(initialValues.mode, raw);
  }

  function closeModeDialog() {
    if (busy) return;
    modeDialog = cancelModeChange(modeDialog);
    pendingCategories = null;
  }

  async function confirmModeChange() {
    if (!modeDialog.pendingMode || busy) return;
    const nextMode = modeDialog.pendingMode;
    if (!checkRules()) {
      modeDialog = cancelModeChange(modeDialog);
      pendingCategories = null;
      return;
    }
    const categories = clonePrivacyCategories(pendingCategories ?? draftCategories);
    const payload = buildPrivacyFirewallPatch({
      mode: nextMode,
      categories,
      customRules: draftRules
    }).privacyFirewall;
    const ok = await onsave(payload);
    if (!ok) {
      // Restore the old saved values so the error message pairs with the active state.
      draftCategories = clonePrivacyCategories(initialValues.categories);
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
    const payload = buildPrivacyFirewallPatch({
      mode: initialValues.mode,
      categories: draftCategories,
      customRules: draftRules
    }).privacyFirewall;
    const ok = await onsave(payload);
    if (!ok) {
      draftCategories = clonePrivacyCategories(initialValues.categories);
    }
  }
</script>

<section class="rx-card privacy-card" aria-labelledby="privacy-firewall-heading">
  <PrivacyFirewallHeader mode={initialValues.mode} />

  {#if loading}
    <p class="rx-muted">Loading privacy firewall settings…</p>
  {:else}
    {#if showWarning}
      <div
        class="rx-banner privacy-warning"
        class:error={initialValues.mode === 'block'}
        role="status"
        aria-live="polite"
      >
        Prompts are scanned and findings are recorded without values. Each category follows its own action, in every mode except Off: Redact swaps values for placeholders and restores them in the response, Block rejects requests that contain sensitive data, and Log only leaves the request unchanged.
      </div>
    {/if}

    {#if errorMsg}
      <div class="rx-banner error privacy-error" role="alert">
        {errorMsg}
      </div>
    {/if}

    <form class="settings-form privacy-form" onsubmit={handleSaveCategories}>
      <div class="rx-field">
        <label for="privacy-mode-select">Firewall mode</label>
        <select
          id="privacy-mode-select"
          value={initialValues.mode}
          disabled={busy}
          onchange={handleModeSelectChange}
        >
          <option value="off">Off — do not scan prompts</option>
          <option value="log_only">Log only — categories follow their own action</option>
          <option value="redact">Redact — hide values from the provider</option>
          <option value="block">Block — reject sensitive data</option>
        </select>
        <span class="rx-field-hint">
          Changing the mode asks for confirmation before saving.
        </span>
      </div>

      <PrivacyCategoryGrid categories={draftCategories} {busy} onchange={updateCategory} />

      <CustomRulesEditor
        rules={draftRules}
        {busy}
        errorRuleId={shownRuleId}
        errorText={shownRuleError}
        onchange={handleRulesChange}
      />

      {#if rulesError && rulesErrorId === null}
        <div class="rx-banner error privacy-error" role="alert">{rulesError}</div>
      {/if}

      {#if presetNotice}
        <p class="rx-muted privacy-preset-note" role="status">{presetNotice}</p>
      {/if}

      <div class="rx-actions privacy-actions">
        <button class="rx-btn" type="submit" disabled={busy}>
          <Save size={15} />
          <span>Save privacy settings</span>
        </button>
        <button
          class="rx-btn secondary"
          type="button"
          disabled={busy}
          onclick={applyRecommendedPreset}
        >
          <Sparkles size={15} />
          <span>Recommended</span>
        </button>
      </div>
    </form>

    <div class="privacy-test">
      <PrivacyTestText rules={draftRules} />
    </div>
  {/if}
</section>

<PrivacyModeChangeDialog
  open={modeDialog.open}
  copy={dialogCopy}
  {busy}
  onclose={closeModeDialog}
  onconfirm={() => void confirmModeChange()}
/>

<style>
  .privacy-card {
    min-width: 0;
  }

  .privacy-warning,
  .privacy-error {
    margin-bottom: 1rem;
    overflow-wrap: break-word;
  }

  .privacy-form {
    max-width: 42rem;
    min-width: 0;
  }

  .privacy-test {
    max-width: 42rem;
    margin-top: 1.25rem;
    padding-top: 1.25rem;
    border-top: 1px solid var(--rx-border);
  }

  .privacy-form select {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
  }

  .privacy-preset-note {
    margin: 0;
  }

  @media (max-width: 640px) {
    .privacy-card .privacy-form .privacy-actions {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: 0.55rem;
      width: 100%;
    }

    .privacy-card .privacy-form .privacy-actions .rx-btn {
      width: 100%;
      white-space: normal;
    }
  }
</style>
