<script lang="ts">
  import { tick } from 'svelte';
  import PrivacyTabs from '../../privacy/ui/PrivacyTabs.svelte';
  import PrivacyFindingsTab from '../../privacy/ui/PrivacyFindingsTab.svelte';
  import type { PrivacyTabId } from '../../privacy/logic/tabs';
  import type { FindingsDays } from '../../privacy/logic/findings';
  import type { PrivacyFindings } from '../services/privacy-findings-api';
  import CustomRulesEditor from './CustomRulesEditor.svelte';
  import PrivacyCategoryGrid from './PrivacyCategoryGrid.svelte';
  import PrivacyFirewallHeader from './PrivacyFirewallHeader.svelte';
  import PrivacyGuardFailure from './PrivacyGuardFailure.svelte';
  import PrivacyRuleActions from './PrivacyRuleActions.svelte';
  import PrivacySaveBar from './PrivacySaveBar.svelte';
  import PrivacyRuleControls from './PrivacyRuleControls.svelte';
  import PrivacyModePresets from './PrivacyModePresets.svelte';
  import PrivacyModeChangeDialog from './PrivacyModeChangeDialog.svelte';
  import PrivacyTestText from './PrivacyTestText.svelte';
  import { createPrivacyCardState } from '../state/privacy-card-state.svelte';
  import type { CustomRuleDraft, PrivacyFirewallConfig } from '../logic/privacy-pure';

  interface Props {
    initialValues: PrivacyFirewallConfig;
    loading: boolean;
    busy: boolean;
    errorMsg: string;
    tab: PrivacyTabId;
    ruleCounts?: Record<string, number> | null;
    ontabchange: (id: PrivacyTabId) => void;
    onfindings?: (days: FindingsDays, data: PrivacyFindings | null) => void;
    onsave: (config: PrivacyFirewallConfig) => Promise<boolean>;
  }

  let { initialValues, loading, busy, errorMsg, tab, ruleCounts = null, ontabchange, onfindings = () => {}, onsave }: Props = $props();

  // Draft state and actions live in the state module. "Make custom rule" in the Test text
  // opens the rule dialog through the editor; saving goes through card.handleRulesChange.
  let editor = $state<ReturnType<typeof CustomRulesEditor>>();
  const card = createPrivacyCardState({
    initialValues: () => initialValues,
    busy: () => busy,
    errorMsg: () => errorMsg,
    onsave: (config) => onsave(config)
  });

  // The editor stays mounted while its tab is hidden, so the dialog opens after the switch.
  async function makeRule(draft: CustomRuleDraft): Promise<void> {
    ontabchange('rules');
    await tick();
    editor?.openDraft(draft);
  }
</script>

<section class="rx-card privacy-card" aria-labelledby="privacy-firewall-heading">
  <PrivacyFirewallHeader mode={initialValues.mode} />

  {#if loading}
    <p class="rx-muted">Loading privacy firewall settings…</p>
  {:else}
    {#if errorMsg && tab !== 'policy' && tab !== 'rules'}
      <div class="rx-banner error privacy-error" role="alert">
        {errorMsg}
      </div>
    {/if}

    <PrivacyTabs active={tab} onselect={ontabchange} />

    <form class="settings-form privacy-form" onsubmit={card.handleSaveCategories}>
      <div
        class="privacy-panel"
        role="tabpanel"
        id="privacy-panel-policy"
        aria-labelledby="privacy-tab-policy"
        hidden={tab !== 'policy'}
      >
        <PrivacyModePresets
          mode={initialValues.mode}
          {busy}
          onselect={card.selectMode}
          onrecommended={card.applyRecommendedPreset}
        />

        <PrivacyCategoryGrid categories={card.draftCategories} {busy} onchange={card.updateCategory} />

        <PrivacyRuleControls
          controls={card.draftControls}
          {busy}
          serverError={card.controlError}
          onchange={card.handleControlsChange}
        />

        <PrivacyRuleActions
          rows={card.draftActionRows}
          {busy}
          problem={card.actionProblem}
          serverReason={card.controlError?.field === 'ruleActions' ? card.controlError.reason : ''}
          onadd={card.addActionRow}
          onremove={card.removeActionRow}
          onupdate={card.updateActionRow}
        />

        <PrivacyGuardFailure value={card.draftGuard} {busy} onchange={card.setGuardFailure} />
      </div>

      <div
        class="privacy-panel"
        role="tabpanel"
        id="privacy-panel-rules"
        aria-labelledby="privacy-tab-rules"
        hidden={tab !== 'rules'}
      >
        <CustomRulesEditor
          bind:this={editor}
          rules={card.draftRules}
          {busy}
          errorRuleId={card.shownRuleId}
          errorText={card.shownRuleError}
          counts={ruleCounts}
          onchange={card.handleRulesChange}
        />
      </div>

      {#if tab === 'policy' || tab === 'rules'}
        <PrivacySaveBar
          {busy}
          unsavedCount={card.unsavedCount}
          errorMsg={errorMsg || (card.rulesErrorId === null ? card.rulesError : '')}
          note={card.actionProblem ? 'Fix the rule action to save.' : card.presetNotice}
          ondiscard={card.discardChanges}
        />
      {/if}
    </form>

    <div
      class="privacy-panel privacy-test"
      role="tabpanel"
      id="privacy-panel-test"
      aria-labelledby="privacy-tab-test"
      hidden={tab !== 'test'}
    >
      <PrivacyTestText rules={card.draftRules} onmakerule={(draft) => void makeRule(draft)} />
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
      />
    </div>
  {/if}
</section>

<PrivacyModeChangeDialog
  open={card.modeDialogOpen}
  copy={card.dialogCopy}
  {busy}
  onclose={card.closeModeDialog}
  onconfirm={() => void card.confirmModeChange()}
/>

<style>
  .privacy-card {
    min-width: 0;
  }

  .privacy-error {
    margin-bottom: 1rem;
    overflow-wrap: break-word;
  }

  .privacy-form {
    max-width: 42rem;
    min-width: 0;
  }

  .privacy-panel[hidden] {
    display: none;
  }

  .privacy-panel {
    display: grid;
    gap: 1rem;
    min-width: 0;
  }

  .privacy-test {
    max-width: 42rem;
  }
</style>
