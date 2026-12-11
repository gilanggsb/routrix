<script lang="ts">
  import { Braces, Save, Settings, ShieldCheck } from '@lucide/svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import {
    extractSettingsFormValues,
    parseSettingsObject,
    type DefaultFallbackStrategy,
    type SettingsFormValues
  } from '../logic/settings-pure';

  interface Props {
    requireLogin: boolean;
    mitmSudoConfigured: boolean;
    initialValues: SettingsFormValues;
    settingsJsonText: string;
    loading: boolean;
    busy: boolean;
    onsave: (values: SettingsFormValues, advancedJsonText?: string) => Promise<boolean>;
  }

  let {
    requireLogin,
    mitmSudoConfigured,
    initialValues,
    settingsJsonText,
    loading,
    busy,
    onsave
  }: Props = $props();

  let fallbackStrategy: DefaultFallbackStrategy = $state('fallback');
  let showJsonModal = $state(false);
  let draftJsonText = $state('{}');
  let modalError = $state('');

  $effect(() => {
    fallbackStrategy = initialValues.fallbackStrategy;
    draftJsonText = settingsJsonText;
  });

  function openJsonModal() {
    const parsed = parseSettingsObject(settingsJsonText);
    const merged = parsed.ok
      ? { ...parsed.value, fallbackStrategy }
      : { fallbackStrategy };
    draftJsonText = JSON.stringify(merged, null, 2);
    modalError = '';
    showJsonModal = true;
  }

  function closeJsonModal() {
    if (busy) return;
    showJsonModal = false;
    modalError = '';
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsave({ fallbackStrategy }, settingsJsonText);
  }

  async function handleSaveModalJson(event: SubmitEvent) {
    event.preventDefault();
    modalError = '';
    const parsed = parseSettingsObject(draftJsonText);
    if (!parsed.ok) {
      modalError = parsed.error;
      return;
    }
    const nextValues =
      'fallbackStrategy' in parsed.value
        ? extractSettingsFormValues(parsed.value)
        : { fallbackStrategy };
    const ok = await onsave(nextValues, draftJsonText);
    if (ok) {
      showJsonModal = false;
    }
  }
</script>

<section class="rx-card" aria-labelledby="settings-heading">
  <div class="settings-card-header">
    <div class="settings-card-title">
      <Settings size={18} class="settings-card-icon" />
      <div>
        <h2 id="settings-heading">General &amp; Routing Settings</h2>
        <p class="rx-muted settings-subtitle">
          Configure default combo routing behavior and inspect active security protections.
        </p>
      </div>
    </div>

    <div class="security-flags" aria-label="Security flags">
      <span class="rx-badge" class:ok={requireLogin} class:off={!requireLogin}>
        <ShieldCheck size={13} />
        <span>Dashboard Login: {requireLogin ? 'Required' : 'Optional'}</span>
      </span>
      <span class="rx-badge" class:ok={mitmSudoConfigured} class:redacted={!mitmSudoConfigured}>
        <span>MITM Sudo: {mitmSudoConfigured ? 'Configured' : 'Not configured'}</span>
      </span>
    </div>
  </div>

  {#if loading}
    <p class="rx-muted">Loading settings…</p>
  {:else}
    <form class="settings-form" onsubmit={handleSubmit}>
      <div class="rx-field">
        <label for="settings-fallback-strategy">Default Routing Strategy</label>
        <select id="settings-fallback-strategy" bind:value={fallbackStrategy} disabled={busy}>
          <option value="fallback">Fallback — try models in order</option>
          <option value="round-robin">Round Robin — rotate across requests</option>
        </select>
        <span class="rx-field-hint">
          Default strategy for newly created or imported combos without an explicit mode.
        </span>
      </div>

      <div class="rx-actions">
        <button class="rx-btn" type="submit" disabled={busy}>
          <Save size={15} />
          <span>Save Settings</span>
        </button>
        <button
          class="rx-btn secondary"
          type="button"
          disabled={busy}
          onclick={openJsonModal}
        >
          <Braces size={15} />
          <span>Advanced JSON</span>
        </button>
      </div>
    </form>
  {/if}
</section>

<ModalDialog
  open={showJsonModal}
  title="Advanced Settings JSON"
  size="lg"
  onclose={closeJsonModal}
>
  <form class="settings-modal-form" onsubmit={handleSaveModalJson}>
    <p class="rx-muted settings-modal-hint">
      Edit raw non-secret settings fields directly. Protected secret keys remain stripped by the server.
    </p>
    <div class="rx-field">
      <label for="settings-json">Non-secret settings JSON</label>
      <textarea
        id="settings-json"
        class="settings-modal-textarea"
        bind:value={draftJsonText}
        disabled={busy}
      ></textarea>
    </div>

    {#if modalError}
      <p class="settings-modal-error" role="alert">{modalError}</p>
    {/if}

    <div class="rx-actions rx-modal-actions">
      <button class="rx-btn secondary" type="button" disabled={busy} onclick={closeJsonModal}>
        Cancel
      </button>
      <button class="rx-btn" type="submit" disabled={busy}>
        <Save size={15} />
        <span>Save JSON</span>
      </button>
    </div>
  </form>
</ModalDialog>
