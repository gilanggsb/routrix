<script lang="ts">
  import { tick } from 'svelte';
  import { Save, Sparkles } from '@lucide/svelte';
  import PrivacyTabs from '../../privacy/ui/PrivacyTabs.svelte';
  import PrivacyFindingsPlaceholder from '../../privacy/ui/PrivacyFindingsPlaceholder.svelte';
  import type { PrivacyTabId } from '../../privacy/logic/tabs';
  import CustomRulesEditor from './CustomRulesEditor.svelte';
  import PrivacyCategoryGrid from './PrivacyCategoryGrid.svelte';
  import PrivacyFirewallHeader from './PrivacyFirewallHeader.svelte';
  import PrivacyRuleControls from './PrivacyRuleControls.svelte';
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
    ontabchange: (id: PrivacyTabId) => void;
    onsave: (config: PrivacyFirewallConfig) => Promise<boolean>;
  }

  let { initialValues, loading, busy, errorMsg, tab, ontabchange, onsave }: Props = $props();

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
    {#if card.showWarning}
      <div
        class="rx-banner privacy-warning"
        class:error={initialValues.mode === 'block'}
        role="note"
      >
        Prompts are scanned and findings are recorded without values. Each category follows its own action, in every mode except Off: Redact swaps values for placeholders and restores them in the response, Block rejects requests that contain sensitive data, and Log only leaves the request unchanged.
      </div>
    {/if}

    {#if errorMsg}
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
        <div class="rx-field">
          <label for="privacy-mode-select">Firewall mode</label>
          <select
            id="privacy-mode-select"
            value={initialValues.mode}
            disabled={busy}
            onchange={card.handleModeSelectChange}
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

        <PrivacyCategoryGrid categories={card.draftCategories} {busy} onchange={card.updateCategory} />

        <PrivacyRuleControls
          controls={card.draftControls}
          {busy}
          serverError={card.controlError}
          onchange={card.handleControlsChange}
        />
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
          onchange={card.handleRulesChange}
        />
      </div>

      {#if tab === 'policy' || tab === 'rules'}
        {#if card.rulesError && card.rulesErrorId === null}
          <div class="rx-banner error privacy-error" role="alert">{card.rulesError}</div>
        {/if}

        {#if card.presetNotice}
          <p class="rx-muted privacy-preset-note" role="status">{card.presetNotice}</p>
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
            onclick={card.applyRecommendedPreset}
          >
            <Sparkles size={15} />
            <span>Recommended</span>
          </button>
        </div>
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
      <PrivacyFindingsPlaceholder />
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

  .privacy-warning,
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
