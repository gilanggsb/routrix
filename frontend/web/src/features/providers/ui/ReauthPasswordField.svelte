<script lang="ts">
  import { KeyRound } from '@lucide/svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';

  interface Props {
    value: string;
    reason: string;
    error: string;
    disabled: boolean;
  }

  let { value = $bindable(), reason, error, disabled }: Props = $props();
  let input: HTMLInputElement | undefined = $state();

  // Focus when the field appears, and again after a retry re-enables it.
  $effect(() => {
    if (!disabled) input?.focus();
  });
</script>

<div class="rx-field reauth-field">
  <StatusBanner errorMsg={error} />
  <p id="provider-reauth-reason" class="rx-muted">{reason}</p>
  <label for="provider-reauth-password">
    <KeyRound size={13} />
    <span>Dashboard Password</span>
  </label>
  <input
    bind:this={input}
    id="provider-reauth-password"
    type="password"
    autocomplete="current-password"
    aria-describedby="provider-reauth-reason"
    bind:value
    {disabled}
    required
  />
</div>
