<script lang="ts">
  import { onMount } from 'svelte';
  import {
    endSession,
    requireSession,
    submitChat,
    type DashboardState
  } from '../../../features/auth/logic/session';
  import './chat.css';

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

<main class="chat-shell rx-dark-page">
  <section class="chat-card" aria-labelledby="chat-title">
    <p class="eyebrow">Production dashboard</p>
    <h1 id="chat-title">Dashboard chat</h1>
    <p>Requests use same-origin cookie authentication and CSRF protection. Provider chat remains disabled.</p>

    {#if state === 'authenticated' || state === 'submitting' || state === 'chat-unavailable'}
      <nav class="chat-nav" aria-label="Core workspace">
        <a href="/dashboard">Overview</a>
        <a href="/dashboard/providers">Providers</a>
        <a href="/dashboard/keys">API Keys</a>
        <a href="/dashboard/models">Models &amp; Combos</a>
        <a href="/dashboard/proxy-pools">Proxy Pools</a>
        <a href="/dashboard/usage">Usage</a>
        <a href="/dashboard/settings">Settings</a>
      </nav>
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
