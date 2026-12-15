<script lang="ts">
  import { KeyRound } from '@lucide/svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { submitPasswordChange } from '../logic/password';

  interface Props {
    onchanged?: () => void;
  }

  let { onchanged }: Props = $props();

  let current = $state('');
  let next = $state('');
  let confirm = $state('');
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    errorMsg = '';
    notice = '';
    const result = await submitPasswordChange({ current, next, confirm });
    busy = false;
    if (!result.ok) {
      errorMsg = result.error;
      return;
    }
    current = '';
    next = '';
    confirm = '';
    notice = 'Password changed. Other sessions were signed out.';
    onchanged?.();
  }
</script>

<form class="rx-password-form" onsubmit={handleSubmit}>
  <div class="rx-field">
    <label for="password-current">Current password</label>
    <input
      id="password-current"
      name="currentPassword"
      type="password"
      autocomplete="current-password"
      bind:value={current}
      disabled={busy}
      required
    />
  </div>
  <div class="rx-field">
    <label for="password-new">New password</label>
    <input
      id="password-new"
      name="newPassword"
      type="password"
      autocomplete="new-password"
      bind:value={next}
      disabled={busy}
      required
    />
    <span class="rx-field-hint">8 to 4096 bytes. Do not use a default password.</span>
  </div>
  <div class="rx-field">
    <label for="password-confirm">Confirm new password</label>
    <input
      id="password-confirm"
      name="confirmPassword"
      type="password"
      autocomplete="new-password"
      bind:value={confirm}
      disabled={busy}
      required
    />
  </div>

  <StatusBanner {errorMsg} {notice} />

  <div class="rx-actions">
    <button class="rx-btn" type="submit" disabled={busy}>
      <KeyRound size={15} />
      <span>{busy ? 'Changing…' : 'Change password'}</span>
    </button>
  </div>
</form>
