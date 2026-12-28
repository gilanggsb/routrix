<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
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
    let result: Awaited<ReturnType<typeof submitPasswordChange>>;
    try {
      result = await submitPasswordChange({ current, next, confirm });
    } finally {
      busy = false;
    }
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
    <label for="password-current">Current Password</label>
    <input
      id="password-current"
      name="currentPassword"
      type="password"
      autocomplete="current-password"
      placeholder="Enter current password"
      bind:value={current}
      disabled={busy}
      required
    />
  </div>
  <div class="rx-password-pair">
    <div class="rx-field">
      <label for="password-new">New Password</label>
      <input
        id="password-new"
        name="newPassword"
        type="password"
        autocomplete="new-password"
        placeholder="Enter new password"
        bind:value={next}
        disabled={busy}
        required
      />
    </div>
    <div class="rx-field">
      <label for="password-confirm">Confirm New Password</label>
      <input
        id="password-confirm"
        name="confirmPassword"
        type="password"
        autocomplete="new-password"
        placeholder="Confirm new password"
        bind:value={confirm}
        disabled={busy}
        required
      />
    </div>
  </div>

  <StatusBanner {errorMsg} {notice} />

  <div class="rx-actions">
    <Button type="submit" disabled={busy}>
      {busy ? 'Updating…' : 'Update Password'}
    </Button>
  </div>
</form>
