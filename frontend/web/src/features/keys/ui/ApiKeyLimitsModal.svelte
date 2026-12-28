<script lang="ts">
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import {
    LIMIT_FIELD_SPECS,
    buildLimitsPayload,
    limitsDraftFromMeta,
    type ApiKeyLimitsDraft,
    type LimitFieldKey
  } from '../logic/limits-pure';
  import {
    buildPrivacyPolicyPayload,
    privacyStateFromKey,
    type PrivacyKeyState
  } from '../logic/privacy-override';
  import { defaultPrivacyFirewall, type PrivacyFirewallConfig } from '../../settings/logic/privacy-pure';
  import type { ApiKeyUpdatePayload } from '../services/keys-api';
  import PrivacyOverrideSection from './PrivacyOverrideSection.svelte';
  import './ApiKeyLimitsModal.css';

  interface Props {
    apiKey: ApiKeyMeta | null;
    globalPrivacy: PrivacyFirewallConfig;
    /** This key's limits save runs. Locks the form and the dialog close. */
    saving: boolean;
    onsave: (key: ApiKeyMeta, payload: ApiKeyUpdatePayload) => Promise<string | null>;
    onclose: () => void;
  }

  let { apiKey, globalPrivacy, saving, onsave, onclose }: Props = $props();

  let draft: ApiKeyLimitsDraft = $state(limitsDraftFromMeta(null));
  let privacy: PrivacyKeyState = $state(privacyStateFromKey(null, defaultPrivacyFirewall()));
  let modalError = $state('');
  let initializedKeyId: string | null = $state(null);

  $effect(() => {
    const nextId = apiKey?.id ?? null;
    if (nextId !== initializedKeyId) {
      initializedKeyId = nextId;
      draft = limitsDraftFromMeta(apiKey);
      privacy = privacyStateFromKey(apiKey?.privacyPolicy, globalPrivacy);
      modalError = '';
    }
  });

  function toggleUnlimited(key: LimitFieldKey, checked: boolean) {
    draft[key] = { ...draft[key], unlimited: checked };
    if (modalError) modalError = '';
  }

  function updateRawValue(key: LimitFieldKey, value: string) {
    draft[key] = { ...draft[key], rawValue: value };
    if (modalError) modalError = '';
  }

  function clearModalError() {
    if (modalError) modalError = '';
  }

  const tokenSpecs = LIMIT_FIELD_SPECS.filter((s) => s.section === 'tokens');
  const speedSpecs = LIMIT_FIELD_SPECS.filter((s) => s.section === 'speed');

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!apiKey || saving) return;
    const built = buildLimitsPayload(draft);
    if (!built.ok) {
      modalError = built.error;
      return;
    }
    modalError = '';
    const privacyPolicy = buildPrivacyPolicyPayload(
      privacy.choice,
      privacy.draft,
      apiKey.privacyPolicy
    );
    const payload: ApiKeyUpdatePayload =
      privacyPolicy === undefined ? built.payload : { ...built.payload, privacyPolicy };
    const saveError = await onsave(apiKey, payload);
    if (saveError) {
      modalError = saveError;
    }
  }
</script>

<ModalDialog
  open={apiKey !== null}
  title={apiKey ? `Limits for "${apiKey.name}"` : 'API Key Limits'}
  {onclose}
  closeDisabled={saving}
>
  <form class="key-limits-form" onsubmit={handleSubmit}>
    {#if modalError}
      <div class="rx-banner error" role="alert">{modalError}</div>
    {/if}

    <div class="key-limits-section">
      <div class="key-limits-section-head">
        <h3>Token Budget</h3>
        <span>How many tokens this key can use</span>
      </div>
      <div class="key-limits-list">
        {#each tokenSpecs as spec (spec.key)}
          {@const field = draft[spec.key]}
          <div class="key-limit-item">
            <div class="key-limit-head">
              <label for={`limit-input-${spec.key}`}>{spec.label}</label>
              <label class="key-limit-unlimited" for={`limit-unlimited-${spec.key}`}>
                <input
                  id={`limit-unlimited-${spec.key}`}
                  type="checkbox"
                  checked={field.unlimited}
                  disabled={saving}
                  aria-label={`No limit for ${spec.label}`}
                  onchange={(e) => toggleUnlimited(spec.key, e.currentTarget.checked)}
                />
                <span>No limit</span>
              </label>
            </div>
            <div class="key-limit-input-row">
              <input
                id={`limit-input-${spec.key}`}
                class="key-limit-input"
                type="text"
                inputmode="numeric"
                value={field.rawValue}
                placeholder={field.unlimited ? 'No limit' : spec.placeholder}
                disabled={field.unlimited || saving}
                oninput={(e) => updateRawValue(spec.key, e.currentTarget.value)}
              />
              <span class="key-limit-unit">{spec.unit}</span>
            </div>
            <p class="key-limit-hint">{spec.hint}</p>
          </div>
        {/each}
      </div>
    </div>

    <div class="key-limits-section">
      <div class="key-limits-section-head">
        <h3>Speed Limit</h3>
        <span>How fast this key can send requests</span>
      </div>
      <div class="key-limits-list">
        {#each speedSpecs as spec (spec.key)}
          {@const field = draft[spec.key]}
          <div class="key-limit-item">
            <div class="key-limit-head">
              <label for={`limit-input-${spec.key}`}>{spec.label}</label>
              <label class="key-limit-unlimited" for={`limit-unlimited-${spec.key}`}>
                <input
                  id={`limit-unlimited-${spec.key}`}
                  type="checkbox"
                  checked={field.unlimited}
                  disabled={saving}
                  aria-label={`No limit for ${spec.label}`}
                  onchange={(e) => toggleUnlimited(spec.key, e.currentTarget.checked)}
                />
                <span>No limit</span>
              </label>
            </div>
            <div class="key-limit-input-row">
              <input
                id={`limit-input-${spec.key}`}
                class="key-limit-input"
                type="text"
                inputmode="numeric"
                value={field.rawValue}
                placeholder={field.unlimited ? 'No limit' : spec.placeholder}
                disabled={field.unlimited || saving}
                oninput={(e) => updateRawValue(spec.key, e.currentTarget.value)}
              />
              <span class="key-limit-unit">{spec.unit}</span>
            </div>
            <p class="key-limit-hint">{spec.hint}</p>
          </div>
        {/each}
      </div>
    </div>

    <PrivacyOverrideSection
      bind:choice={privacy.choice}
      bind:draft={privacy.draft}
      globalPolicy={globalPrivacy}
      busy={saving}
      onchange={clearModalError}
    />

    <p class="key-limits-footnote">
      Tokens are counted after each reply finishes. Daily &amp; monthly resets follow UTC time;
      speed limits clear on server restart.
    </p>

    <div class="rx-modal-actions">
      <div class="rx-modal-actions-right">
        <Button variant="secondary" disabled={saving} onclick={onclose}>Cancel</Button>
        <Button type="submit" loading={saving} loadingLabel="Saving…">Save limits</Button>
      </div>
    </div>
  </form>
</ModalDialog>
