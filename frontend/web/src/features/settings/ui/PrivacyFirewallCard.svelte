<script lang="ts">
  import { onMount, tick } from 'svelte';
  import PrivacyTabs from '../../privacy/ui/PrivacyTabs.svelte';
  import PrivacyFindingsTab from '../../privacy/ui/PrivacyFindingsTab.svelte';
  import type { PrivacyTabId } from '../../privacy/logic/tabs';
  import type { FindingsDays } from '../../privacy/logic/findings';
  import { applyRuleShortcut, type RuleShortcutKind } from '../../privacy/logic/rule-shortcut';
  import type { PrivacyFindings } from '../services/privacy-findings-api';
  import CustomRulesEditor from './CustomRulesEditor.svelte';
  import PrivacyCategoryGrid from './PrivacyCategoryGrid.svelte';
  import PrivacyGuardFailure from './PrivacyGuardFailure.svelte';
  import PrivacySaveBar from './PrivacySaveBar.svelte';
  import PrivacyRuleControls from './PrivacyRuleControls.svelte';
  import PrivacyModePresets from './PrivacyModePresets.svelte';
  import PrivacyModeChangeDialog from './PrivacyModeChangeDialog.svelte';
  import PrivacySection from './PrivacySection.svelte';
  import PrivacyTestText from './PrivacyTestText.svelte';
  import type { PrivacyWriteResult } from '../logic/privacy-write-lock';
  import { createPrivacyCardState } from '../state/privacy-card-state.svelte';
  import { ownActionRuleIds } from '../../privacy/logic/privacy-summary';
  import { EMPTY_RULE_FILTER, type RuleFilter, type ServerRule } from '../../privacy/logic/rules-table';
  import { listPrivacyRules } from '../services/settings-api';
  import {
    clonePrivacyNer,
    effectivePrivacyPreset,
    type CustomRuleDraft,
    type PrivacyFirewallConfig
  } from '../logic/privacy-pure';

  interface Props {
    initialValues: PrivacyFirewallConfig;
    loading: boolean;
    /** True while any privacy save runs. Locks the save bar, not the draft controls. */
    busy: boolean;
    /** True while the settings page runs a full-page action (import database, restart). Locks NER. */
    locked?: boolean;
    /** True while any privacy write runs. Locks the findings shortcuts. */
    ruleBusy?: boolean;
    /** True while "Save privacy settings" runs. */
    saving?: boolean;
    /** True while the mode change dialog save runs. */
    modeSaving?: boolean;
    errorMsg: string;
    tab: PrivacyTabId;
    ruleCounts?: Record<string, number> | null;
    ontabchange: (id: PrivacyTabId) => void;
    onfindings?: (days: FindingsDays, data: PrivacyFindings | null) => void;
    onsave: (
      config: PrivacyFirewallConfig,
      key?: 'save:privacy' | 'mode:privacy' | 'ner' | 'rule:shortcut'
    ) => Promise<PrivacyWriteResult>;
  }

  let { initialValues, loading, busy, locked = false, ruleBusy = false, saving = false, modeSaving = false, errorMsg, tab, ruleCounts = null, ontabchange, onfindings = () => {}, onsave }: Props = $props();

  // Show the placeholder only before the first load. A reload keeps the children mounted.
  let hasLoaded = $state(false);
  $effect(() => {
    if (!loading) hasLoaded = true;
  });

  // Draft state and actions live in the state module. "Make custom rule" in the Test text
  // opens the rule dialog through the editor; saving goes through card.handleRulesChange.
  let editor = $state<ReturnType<typeof CustomRulesEditor>>();
  const card = createPrivacyCardState({
    initialValues: () => initialValues,
    busy: () => modeSaving,
    writeLocked: () => busy,
    errorMsg: () => errorMsg,
    onsave: (config, key) => onsave(config, key)
  });

  // Built-in and catalog rules, loaded once for the Policy counts and the Rules table.
  let serverRules = $state<ServerRule[]>([]);
  let listFailed = $state(false);
  onMount(() => {
    void listPrivacyRules().then((res) => {
      if (res.ok) serverRules = res.data.rules;
      else listFailed = true;
    });
  });

  // Rules table filters. "See in Rules" links set them from the Policy tab.
  let ruleFilter = $state<RuleFilter>({ ...EMPTY_RULE_FILTER });
  function seeRules(category = '') {
    ruleFilter = { query: '', category, changedOnly: true };
    ontabchange('rules');
  }

  // Findings shortcut: add one ruleActions or disabledRules entry to the saved policy and save.
  async function saveRuleShortcut(ruleId: string, kind: RuleShortcutKind): Promise<boolean> {
    const next = applyRuleShortcut(initialValues, ruleId, kind);
    if (!next.config) return false;
    return (await onsave(next.config, 'rule:shortcut')) === 'saved';
  }

  // The editor stays mounted while its tab is hidden, so the dialog opens after the switch.
  async function makeRule(draft: CustomRuleDraft): Promise<void> {
    ontabchange('rules');
    await tick();
    editor?.openDraft(draft);
  }
</script>

<!-- Page-level landmark. The tabs and section cards sit directly on the page. -->
<div class="privacy-root" role="region" aria-label="Privacy Firewall">
  {#if loading && !hasLoaded}
    <p class="rx-muted">Loading privacy firewall settings…</p>
  {:else}
    {#if errorMsg && tab !== 'policy' && tab !== 'rules'}
      <div class="rx-banner error privacy-error" role="alert">
        {errorMsg}
      </div>
    {/if}

    <PrivacyTabs active={tab} onselect={ontabchange} />

    <form class="privacy-form" onsubmit={card.handleSaveCategories}>
      <div
        class="privacy-panel"
        role="tabpanel"
        id="privacy-panel-policy"
        aria-labelledby="privacy-tab-policy"
        hidden={tab !== 'policy'}
      >
        <PrivacyModePresets
          mode={initialValues.mode}
          preset={effectivePrivacyPreset(initialValues.mode, initialValues.categories)}
          busy={false}
          onselect={card.selectMode}
          onrecommended={card.applyRecommendedPreset}
        >
          <PrivacyGuardFailure value={card.draftGuard} busy={false} onchange={card.setGuardFailure} />
        </PrivacyModePresets>

        <PrivacyCategoryGrid
          categories={card.draftCategories}
          saved={initialValues.categories}
          mode={initialValues.mode}
          nerDraft={card.nerDraft}
          savedNer={clonePrivacyNer(initialValues.ner)}
          {locked}
          ruleIds={ownActionRuleIds(
            card.draftActionRows.map((row) => row.id),
            card.draftControls.disabledRules
          )}
          {serverRules}
          customRules={card.draftRules}
          onchange={card.updateCategory}
          onseerules={seeRules}
        />
      </div>

      <div
        class="privacy-panel"
        role="tabpanel"
        id="privacy-panel-rules"
        aria-labelledby="privacy-tab-rules"
        hidden={tab !== 'rules'}
      >
        <PrivacyRuleControls
          controls={card.draftControls}
          busy={false}
          serverError={card.controlError}
          onchange={card.handleControlsChange}
        />
        <CustomRulesEditor
          bind:this={editor}
          rules={card.draftRules}
          categories={card.draftCategories}
          busy={false}
          errorRuleId={card.shownRuleId}
          errorText={card.shownRuleError}
          counts={ruleCounts}
          {serverRules}
          {listFailed}
          disabledRules={card.draftControls.disabledRules}
          actionRows={card.draftActionRows}
          actionProblem={card.actionProblem?.message ??
            (card.controlError?.field === 'ruleActions' || card.controlError?.field === 'disabledRules'
              ? card.controlError.reason
              : '')}
          bind:filter={ruleFilter}
          onchange={card.handleRulesChange}
          onchoice={card.setRuleChoice}
        />
      </div>

      {#if tab === 'policy' || tab === 'rules'}
        <PrivacySaveBar
          {busy}
          {saving}
          unsavedCount={card.unsavedCount}
          errorMsg={errorMsg || (card.rulesErrorId === null ? card.rulesError : '')}
          note={card.actionProblem ? 'Fix the rule action to save.' : card.presetNotice}
          ondiscard={card.discardChanges}
        />
      {/if}
    </form>

    <div
      class="privacy-panel"
      role="tabpanel"
      id="privacy-panel-test"
      aria-labelledby="privacy-tab-test"
      hidden={tab !== 'test'}
    >
      <PrivacySection
        id="privacy-test-heading"
        title="Test text"
        hint="Paste a prompt to see what the firewall would find with your current rules."
      >
        <PrivacyTestText rules={card.draftRules} onmakerule={(draft) => void makeRule(draft)} />
      </PrivacySection>
    </div>

    <div
      class="privacy-panel"
      role="tabpanel"
      id="privacy-panel-findings"
      aria-labelledby="privacy-tab-findings"
      hidden={tab !== 'findings'}
    >
      <PrivacyFindingsTab
        onloaded={onfindings}
        ongotopolicy={() => ontabchange('policy')}
        onmakerule={(draft) => void makeRule(draft)}
        policy={initialValues}
        busy={ruleBusy}
        unsavedCount={card.unsavedCount}
        onruleshortcut={saveRuleShortcut}
      />
    </div>
  {/if}
</div>

<PrivacyModeChangeDialog
  open={card.modeDialogOpen}
  copy={card.dialogCopy}
  busy={modeSaving}
  confirmDisabled={busy}
  notice={card.modeDialogNotice}
  onclose={card.closeModeDialog}
  onconfirm={() => void card.confirmModeChange()}
/>

<style>
  .privacy-root {
    min-width: 0;
  }

  .privacy-error {
    margin-bottom: 1rem;
    overflow-wrap: break-word;
  }

  .privacy-form {
    display: grid;
    gap: 1.25rem;
    min-width: 0;
  }

  .privacy-panel[hidden] {
    display: none;
  }

  .privacy-panel {
    display: grid;
    gap: 1.25rem;
    min-width: 0;
  }
</style>
