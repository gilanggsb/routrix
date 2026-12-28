<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { onMount } from 'svelte';
  import { initialLoginState, submitLogin, type LoginState } from '../logic/login';
  import { DEFAULT_PASSWORD } from '../logic/password';
  import { fetchDefaultPassword } from '../services/auth-api';
  import './LoginForm.css';

  let password = $state('');
  let loginState: LoginState = $state('checking');

  let showDefaultHint = $state(false);

  onMount(async () => {
    void fetchDefaultPassword().then((isDefault) => (showDefaultHint = isDefault));
    loginState = await initialLoginState();
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    loginState = 'submitting';
    const candidate = password;
    password = '';
    loginState = await submitLogin(candidate);
  }
</script>

<div class="login-form">
  <form onsubmit={handleSubmit}>
    <label for="password">Dashboard password</label>
    <input
      id="password"
      name="password"
      type="password"
      autocomplete="current-password"
      bind:value={password}
      required
    />
    {#if showDefaultHint}
      <span class="login-hint">default: <code>{DEFAULT_PASSWORD}</code></span>
    {/if}
    <Button unstyled type="submit" disabled={loginState === 'checking' || loginState === 'submitting'}>
      {loginState === 'submitting' ? 'Signing in…' : 'Sign in'}
    </Button>
  </form>

  <div class="status" role="status" aria-live="polite">
    {#if loginState === 'checking'}
      <strong>Checking session…</strong>
    {:else if loginState === 'submitting'}
      <strong>Signing in…</strong>
    {:else if loginState === 'invalid'}
      <strong>Sign-in denied.</strong> Check the password and try again.
    {:else if loginState === 'unavailable'}
      <strong>Authentication unavailable.</strong> The local server is not configured.
    {:else}
      <strong>Sign in required.</strong> Use the locally configured dashboard password.
    {/if}
  </div>
</div>
