<script lang="ts">
  import { Save, Sparkles } from '@lucide/svelte';
  import CustomRulesEditor from './CustomRulesEditor.svelte';
  import PrivacyCategoryGrid from './PrivacyCategoryGrid.svelte';
  import PrivacyFirewallHeader from './PrivacyFirewallHeader.svelte';
  import PrivacyRuleControls from './PrivacyRuleControls.svelte';
  import PrivacyModeChangeDialog from './PrivacyModeChangeDialog.svelte';
  import PrivacyTestText from './PrivacyTestText.svelte';
  import { createPrivacyCardState } from '../state/privacy-card-state.svelte';
  import type { PrivacyFirewallConfig } from '../logic/privacy-pure';

  interface Props {
    initialValues: PrivacyFirewallConfig;
    loading: boolean;
    busy: boolean;
    errorMsg: string;
    onsave: (config: PrivacyFirewallConfig) => Promise<boolean>;
  }

  let { initialValues, loading, busy, errorMsg, onsave }: Props = $props();

  // Draft state and actions live in the state module. "Make custom rule" in the Test text
  // opens the rule dialog through the editor; saving goes through card.handleRulesChange.
  let editor = $state<ReturnType<typeof CustomRulesEditor>>();
  const card = createPrivacyCardState({
    initialValues: () => initialValues,
    busy: () => busy,
    errorMsg: () => errorMsg,
    onsave: (config) => onsave(config)
  });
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

    <form class="settings-form privacy-form" onsubmit={card.handleSaveCategories}>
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

      <CustomRulesEditor
        bind:this={editor}
        rules={card.draftRules}
        {busy}
        errorRuleId={card.shownRuleId}
        errorText={card.shownRuleError}
        onchange={card.handleRulesChange}
      />

      <PrivacyRuleControls
        controls={card.draftControls}
        {busy}
        serverError={card.controlError}
        onchange={card.handleControlsChange}
      />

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
    </form>

    <div class="privacy-test">
      <PrivacyTestText rules={card.draftRules} onmakerule={(draft) => editor?.openDraft(draft)} />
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
