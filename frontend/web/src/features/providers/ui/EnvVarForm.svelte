<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import type { ReauthStep } from '../logic/providers';
  import { envVarNameError, normalizeEnvVarName } from '../logic/providers-pure';
  import ReauthPasswordField from './ReauthPasswordField.svelte';

  interface Props {
    /** The variable that gets a new value. Null adds a new one. */
    editingName: string | null;
    saving: boolean;
    errorMsg: string;
    onsubmitVar: (name: string, value: string, reauthPassword: string) => Promise<ReauthStep | null>;
    oncancel: () => void;
  }

  let { editingName, saving, errorMsg, onsubmitVar, oncancel }: Props = $props();

  let name = $state('');
  let value = $state('');
  let reauth = $state<ReauthStep | null>(null);
  let reauthPassword = $state('');
  let nameError = $derived(editingName ? '' : envVarNameError(name));

  let showNameError = $derived(Boolean(name && nameError));

  function handleNameInput(event: Event & { currentTarget: HTMLInputElement }) {
    const input = event.currentTarget;
    const { selectionStart, selectionEnd } = input;
    name = normalizeEnvVarName(input.value);
    input.value = name;
    // Writing the value moves the caret to the end.
    input.setSelectionRange(selectionStart, selectionEnd);
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (nameError) return;
    const password = reauthPassword;
    reauthPassword = '';
    reauth = await onsubmitVar(editingName ?? name, value, password);
  }
</script>

<form class="rx-form-grid" onsubmit={handleSubmit}>
  {#if !editingName}
    <div class="rx-field span-all">
      <label for="env-name">Name</label>
      <input
        id="env-name"
        type="text"
        value={name}
        oninput={handleNameInput}
        placeholder="TEAM_TOKEN"
        autocomplete="off"
        autocapitalize="characters"
        spellcheck="false"
        aria-invalid={showNameError}
        aria-describedby="env-name-hint"
        disabled={saving}
        required
      />
      <span id="env-name-hint" class="rx-field-hint" class:is-error={showNameError}>
        {showNameError ? nameError : 'Use A-Z, 0-9 and _. Start with a letter.'}
      </span>
    </div>
  {/if}
  <div class="rx-field span-all">
    <label for="env-value">{editingName ? 'New value' : 'Value'}</label>
    <input
      id="env-value"
      type="password"
      bind:value
      autocomplete="new-password"
      aria-describedby="env-value-hint"
      disabled={saving}
      required
    />
    <span id="env-value-hint" class="rx-field-hint">Stored encrypted, never shown again.</span>
  </div>

  {#if reauth}
    <div class="span-all">
      <ReauthPasswordField
        bind:value={reauthPassword}
        reason={reauth.reason}
        error={reauth.error}
        disabled={saving}
      />
    </div>
  {/if}

  {#if errorMsg}
    <div class="span-all">
      <StatusBanner {errorMsg} />
    </div>
  {/if}

  <div class="rx-actions rx-modal-actions span-all">
    <div class="rx-modal-actions-right">
      <Button variant="secondary" disabled={saving} onclick={oncancel}>Cancel</Button>
      <Button type="submit" loading={saving} disabled={Boolean(nameError)}>
        {editingName ? 'Save value' : 'Add variable'}
      </Button>
    </div>
  </div>
</form>
