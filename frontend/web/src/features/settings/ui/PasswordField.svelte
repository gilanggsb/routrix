<script lang="ts">
  import { KeyRound } from '@lucide/svelte';

  interface Props {
    id: string;
    value: string;
    disabled: boolean;
  }

  let { id, value = $bindable(), disabled }: Props = $props();
</script>

<div class="rx-field">
  <label for={id}>
    <KeyRound size={13} class="inline-label-icon" />
    <span>Dashboard Password</span>
  </label>
  <input
    {id}
    type="password"
    autocomplete="current-password"
    placeholder="Enter dashboard password"
    bind:value
    {disabled}
  />
</div>
