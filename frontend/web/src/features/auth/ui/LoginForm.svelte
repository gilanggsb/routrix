<script lang="ts">
  import { onMount } from 'svelte';
  import { initialLoginState, submitLogin, type LoginState } from '../logic/login';

  let password = '';
  let state: LoginState = 'checking';

  onMount(async () => {
    state = await initialLoginState();
  });

  async function submit() {
    state = 'submitting';
    const candidate = password;
    password = '';
    state = await submitLogin(candidate);
  }
</script>

<form on:submit|preventDefault={submit}>
  <label for="password">Dashboard password</label>
  <input
    id="password"
    name="password"
    type="password"
    autocomplete="current-password"
    bind:value={password}
    required
  />
  <button type="submit" disabled={state === 'checking' || state === 'submitting'}>
    {state === 'submitting' ? 'Signing in…' : 'Sign in'}
  </button>
</form>

<div class="status" role="status" aria-live="polite">
  {#if state === 'checking'}
    <strong>Checking session…</strong>
  {:else if state === 'submitting'}
    <strong>Signing in…</strong>
  {:else if state === 'invalid'}
    <strong>Sign-in denied.</strong> Check the password and try again.
  {:else if state === 'unavailable'}
    <strong>Authentication unavailable.</strong> The local server is not configured.
  {:else}
    <strong>Sign in required.</strong> Use the locally configured dashboard password.
  {/if}
</div>

<style>
  form { display: grid; gap: 0.75rem; margin: 2rem 0 1.25rem; }
  label { font-weight: 700; }
  input, button { min-height: 2.75rem; border-radius: 0.55rem; font: inherit; }
  input { border: 1px solid #526b88; padding: 0 0.8rem; color: #f5f9ff; background: #07101d; }
  button { border: 0; padding: 0 1rem; color: #06111d; background: #78d4ff; font-weight: 800; cursor: pointer; }
  button:disabled { opacity: 0.6; cursor: wait; }
  .status { min-height: 3rem; border-left: 0.25rem solid #78d4ff; padding: 0.8rem 1rem; color: #c8d7e8; background: #0a1728; }
  .status strong { color: #fff; }
</style>
