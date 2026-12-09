<script lang="ts">
  import { onMount } from 'svelte';
  import {
    endSession,
    requireSession,
    submitChat,
    type DashboardState
  } from '../../../features/auth/logic/session';

  let state: DashboardState = 'checking';

  onMount(async () => {
    state = await requireSession();
  });

  async function runChat() {
    state = 'submitting';
    state = await submitChat();
  }

  async function signOut() {
    state = 'submitting';
    state = await endSession();
  }
</script>

<svelte:head>
  <title>Dashboard chat | Routrix</title>
  <meta name="description" content="Authenticated local dashboard chat." />
</svelte:head>

<main class="chat-shell">
  <section class="chat-card" aria-labelledby="chat-title">
    <p class="eyebrow">Production dashboard</p>
    <h1 id="chat-title">Dashboard chat</h1>
    <p>Requests use same-origin cookie authentication and CSRF protection. Provider chat remains disabled.</p>

    {#if state === 'authenticated' || state === 'submitting' || state === 'chat-unavailable'}
      <div class="actions">
        <button type="button" onclick={runChat} disabled={state === 'submitting'}>Try local chat</button>
        <button class="secondary" type="button" onclick={signOut} disabled={state === 'submitting'}>Sign out</button>
      </div>
    {/if}

    <div class="status" role="status" aria-live="polite">
      {#if state === 'checking'}
        <strong>Checking session…</strong>
      {:else if state === 'authenticated'}
        <strong>Authenticated.</strong> Your local session is active.
      {:else if state === 'submitting'}
        <strong>Working…</strong>
      {:else if state === 'chat-unavailable'}
        <strong>Chat unavailable.</strong> No provider was contacted.
      {:else if state === 'auth-unavailable'}
        <strong>Authentication unavailable.</strong> The local server is not configured.
      {:else}
        <strong>Sign in required.</strong>
      {/if}
    </div>
  </section>
</main>

<style>
  :global(body) { margin: 0; min-width: 320px; min-height: 100vh; color: #e6edf6; background: radial-gradient(circle at top left, rgba(58, 135, 173, 0.24), transparent 35rem), #08111f; font-family: ui-sans-serif, system-ui, sans-serif; }
  .chat-shell { min-height: 100vh; display: grid; place-items: center; padding: 2rem; }
  .chat-card { width: min(100%, 38rem); padding: clamp(1.5rem, 5vw, 3rem); border: 1px solid #29415f; border-radius: 1rem; background: rgba(12, 26, 45, 0.94); box-shadow: 0 1.5rem 5rem rgba(0, 0, 0, 0.35); }
  .eyebrow { margin: 0 0 0.5rem; color: #78d4ff; font-size: 0.78rem; font-weight: 700; letter-spacing: 0.12em; text-transform: uppercase; }
  h1 { margin: 0; font-size: clamp(2rem, 8vw, 3.25rem); }
  p { color: #b6c7db; line-height: 1.6; }
  .actions { display: flex; gap: 0.75rem; margin: 2rem 0 1.25rem; }
  button { min-height: 2.75rem; border: 0; border-radius: 0.55rem; padding: 0 1rem; color: #06111d; background: #78d4ff; font: inherit; font-weight: 800; cursor: pointer; }
  button.secondary { color: #e6edf6; background: #29415f; }
  button:disabled { opacity: 0.6; cursor: wait; }
  .status { min-height: 3rem; border-left: 0.25rem solid #78d4ff; padding: 0.8rem 1rem; color: #c8d7e8; background: #0a1728; }
  .status strong { color: #fff; }
</style>
