<script lang="ts">
  import { onMount } from 'svelte';
  import { initialLoginState, submitLogin, type LoginState } from '../logic/login';
  import './LoginForm.css';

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

<div class="login-form">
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
</div>
