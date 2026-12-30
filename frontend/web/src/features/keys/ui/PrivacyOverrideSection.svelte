<script lang="ts">
  import { Lock, Plus, X } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import { privacyModeLabel, type PrivacyFirewallConfig } from '../../settings/logic/privacy-pure';
  import {
    GUARD_FAILURE_OPTIONS,
    OVERRIDE_ACTIONS,
    OVERRIDE_CATEGORIES,
    OVERRIDE_MODES,
    addDisabledRule,
    globalPolicySummary,
    removeDisabledRule,
    type PrivacyChoice,
    type PrivacyOverrideDraft
  } from '../logic/privacy-override';
  import './PrivacyOverrideSection.css';

  interface Props {
    choice: PrivacyChoice;
    draft: PrivacyOverrideDraft;
    globalPolicy: PrivacyFirewallConfig;
    busy: boolean;
    onchange: () => void;
  }

  let {
    choice = $bindable(),
    draft = $bindable(),
    globalPolicy,
    busy,
    onchange
  }: Props = $props();

  let ruleInput = $state('');
  let ruleError = $state('');

  // A key already on mode "block" keeps that choice visible.
  let modes = $derived(OVERRIDE_MODES.includes(draft.mode) ? OVERRIDE_MODES : [...OVERRIDE_MODES, draft.mode]);

  function pickChoice(next: PrivacyChoice) {
    choice = next;
    onchange();
  }

  function disableRule() {
    const result = addDisabledRule(draft, ruleInput);
    if (result.error !== null) {
      ruleError = result.error;
      return;
    }
    ruleError = '';
    ruleInput = '';
    draft = result.draft;
    onchange();
  }

  function enableRule(id: string) {
    draft = removeDisabledRule(draft, id);
    onchange();
  }

  function handleRuleKeydown(event: KeyboardEvent) {
    // Enter adds the rule. It must not submit the surrounding limits form.
    if (event.key !== 'Enter') return;
    event.preventDefault();
    disableRule();
  }
</script>

<div class="key-limits-section" role="radiogroup" aria-labelledby="key-privacy-title">
  <div class="key-limits-section-head">
    <h3 id="key-privacy-title">Privacy policy</h3>
    <span>How the privacy firewall treats this key</span>
  </div>
  <div class="key-limits-list">
    <label class="pp-radio">
      <input
        type="radio"
        name="key-privacy-choice"
        value="global"
        checked={choice === 'global'}
        disabled={busy}
        onchange={() => pickChoice('global')}
      />
      <div>
        <b>Use global policy</b>
        <span>
          Follows the policy on the Privacy page. Currently: {globalPolicySummary(globalPolicy)}.
        </span>
      </div>
    </label>
    <label class="pp-radio">
      <input
        type="radio"
        name="key-privacy-choice"
        value="override"
        checked={choice === 'override'}
        disabled={busy}
        onchange={() => pickChoice('override')}
      />
      <div>
        <b>Override for this key</b>
        <span>Set a separate policy only for this key.</span>
      </div>
    </label>

    {#if choice === 'override'}
      <fieldset class="pp-override" disabled={busy} data-testid="key-privacy-override">
        <legend class="pp-legend">Override settings</legend>
        <div class="pp-grid">
          <div class="rx-field">
            <label for="key-privacy-mode">Mode</label>
            <select id="key-privacy-mode" bind:value={draft.mode} onchange={onchange}>
              {#each modes as mode (mode)}
                <option value={mode}>{privacyModeLabel(mode)}</option>
              {/each}
            </select>
          </div>
          <div class="rx-field">
            <label for="key-privacy-guard">If a safety check fails</label>
            <select id="key-privacy-guard" bind:value={draft.onGuardFailure} onchange={onchange}>
              {#each GUARD_FAILURE_OPTIONS as option (option.value)}
                <option value={option.value}>{option.label}</option>
              {/each}
            </select>
          </div>
        </div>

        <div class="pp-locked">
          <span class="pp-locked-label"><Lock size={15} /> Routrix credentials</span>
          <span class="rx-badge off">Block (locked)</span>
        </div>

        <div class="pp-grid">
          {#each OVERRIDE_CATEGORIES as meta (meta.id)}
            <div class="rx-field">
              <label for={`key-privacy-cat-${meta.id}`}>{meta.label}</label>
              <select
                id={`key-privacy-cat-${meta.id}`}
                bind:value={draft.categories[meta.id]}
                onchange={onchange}
              >
                {#each OVERRIDE_ACTIONS as action (action)}
                  <option value={action}>{privacyModeLabel(action)}</option>
                {/each}
              </select>
            </div>
          {/each}
        </div>

        <div class="rx-field">
          <label for="key-privacy-rule">Disabled rules for this key</label>
          {#if draft.disabledRules.length > 0}
            <ul class="pp-chips" aria-label="Disabled rules for this key">
              {#each draft.disabledRules as id (id)}
                <li class="pp-chip">
                  <span class="rx-mono">{id}</span>
                  <Button
                    iconOnly
                    size="sm"
                    icon={X}
                    label={`Enable ${id} again`}
                    onclick={() => enableRule(id)}
                  />
                </li>
              {/each}
            </ul>
          {/if}
          <div class="pp-add-row">
            <input
              id="key-privacy-rule"
              type="text"
              autocomplete="off"
              spellcheck="false"
              placeholder="catalog-slack-bot-token"
              aria-invalid={ruleError ? 'true' : undefined}
              bind:value={ruleInput}
              onkeydown={handleRuleKeydown}
            />
            <Button variant="secondary" size="sm" icon={Plus} onclick={disableRule}>
              Disable rule
            </Button>
          </div>
          <span class="rx-field-hint">Credential rules cannot be disabled, only other catalog rules.</span>
          {#if ruleError}
            <p class="pp-error" role="alert">{ruleError}</p>
          {/if}
        </div>

        <div class="rx-banner pp-note">
          Credential rules always block, even with an override. Allowlist and custom rules still come
          from the global policy.
        </div>
      </fieldset>
    {/if}
  </div>
</div>
