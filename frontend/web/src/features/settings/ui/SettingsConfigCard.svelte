<script lang="ts">
  import { Braces, Save, ShieldCheck } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import {
    extractSettingsFormValues,
    parseSettingsObject,
    type SettingsFormValues
  } from '../logic/settings-pure';

  interface Props {
    requireLogin: boolean;
    mitmSudoConfigured: boolean;
    draft: SettingsFormValues;
    settingsJsonText: string;
    ui: ActionState;
    /** True while a full-page action (import database, restart, update) runs. */
    exclusive: boolean;
    onsave: (values: SettingsFormValues, advancedJsonText?: string) => Promise<boolean>;
  }

  let {
    requireLogin,
    mitmSudoConfigured,
    draft = $bindable({ fallbackStrategy: 'fallback' }),
    settingsJsonText,
    ui,
    exclusive,
    onsave
  }: Props = $props();

  const saving = $derived(isPending(ui, 'save:config'));
  const savingJson = $derived(isPending(ui, 'save:json'));

  let showJsonModal = $state(false);
  let draftJsonText = $state('{}');
  let modalError = $state('');

  $effect(() => {
    draftJsonText = settingsJsonText;
  });

  function openJsonModal() {
    const parsed = parseSettingsObject(settingsJsonText);
    const merged = parsed.ok
      ? { ...parsed.value, fallbackStrategy: draft.fallbackStrategy }
      : { fallbackStrategy: draft.fallbackStrategy };
    draftJsonText = JSON.stringify(merged, null, 2);
    modalError = '';
    showJsonModal = true;
  }

  function closeJsonModal() {
    if (savingJson) return;
    showJsonModal = false;
    modalError = '';
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsave({ fallbackStrategy: draft.fallbackStrategy });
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
        : { fallbackStrategy: draft.fallbackStrategy };
    const ok = await onsave(nextValues, draftJsonText);
    if (ok) {
      showJsonModal = false;
    }
  }
</script>

<form class="settings-section" aria-labelledby="settings-heading" onsubmit={handleSubmit}>
  <h2 id="settings-heading" class="settings-kicker">Routing</h2>

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="settings-fallback-strategy">Default routing strategy</label>
      <p class="settings-row-desc">
        Default strategy for newly created or imported combos without an explicit mode.
      </p>
    </div>
    <div class="settings-ctrl">
      <select
        id="settings-fallback-strategy"
        bind:value={draft.fallbackStrategy}
        disabled={exclusive || saving || savingJson}
      >
        <option value="fallback">Fallback — try in order</option>
        <option value="round-robin">Round Robin — rotate</option>
      </select>
    </div>
  </div>

  <div class="settings-row">
    <div class="settings-row-info">
      <span class="settings-row-label">Raw configuration</span>
      <p class="settings-row-desc">Edit non-secret JSON fields directly in a side drawer.</p>
    </div>
    <div class="settings-ctrl">
      <Button variant="secondary" icon={Braces} disabled={exclusive} onclick={openJsonModal}>
        Advanced JSON
      </Button>
    </div>
  </div>

  <div class="settings-foot">
    <Button
      type="submit"
      icon={Save}
      loading={saving}
      loadingLabel="Saving…"
      disabled={exclusive || savingJson}
    >
      Save Settings
    </Button>
  </div>
</form>

<section class="settings-section" aria-labelledby="settings-protections-heading">
  <h2 id="settings-protections-heading" class="settings-kicker">Runtime Protections</h2>

  <div class="settings-row">
    <div class="settings-row-info">
      <span class="settings-row-label">Dashboard login</span>
      <p class="settings-row-desc">HttpOnly cookie gate on dashboard routes.</p>
    </div>
    <div class="settings-ctrl">
      <span class="rx-badge" class:ok={requireLogin} class:off={!requireLogin}>
        <ShieldCheck size={13} />
        <span>{requireLogin ? 'Required' : 'Optional'}</span>
      </span>
    </div>
  </div>

  <div class="settings-row">
    <div class="settings-row-info">
      <span class="settings-row-label">MITM Sudo</span>
      <p class="settings-row-desc">Local privilege helper for transparent proxy interception.</p>
    </div>
    <div class="settings-ctrl">
      <span class="rx-badge" class:ok={mitmSudoConfigured} class:redacted={!mitmSudoConfigured}>
        <span>{mitmSudoConfigured ? 'Configured' : 'Not configured'}</span>
      </span>
    </div>
  </div>
</section>

<ModalDialog
  open={showJsonModal}
  title="Advanced Settings JSON"
  placement="drawer"
  onclose={closeJsonModal}
  closeDisabled={savingJson}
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
        disabled={exclusive || savingJson}
      ></textarea>
    </div>

    {#if modalError}
      <p class="settings-modal-error" role="alert">{modalError}</p>
    {/if}

    <div class="rx-actions rx-drawer-footer">
      <Button variant="secondary" disabled={savingJson} onclick={closeJsonModal}>Cancel</Button>
      <Button
        type="submit"
        icon={Save}
        loading={savingJson}
        loadingLabel="Saving…"
        disabled={exclusive || saving}
      >
        Save JSON
      </Button>
    </div>
  </form>
</ModalDialog>
