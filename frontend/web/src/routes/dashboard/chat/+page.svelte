<script lang="ts">
  let dashboardCredential = '';
  let state: 'required' | 'submitting' | 'denied' | 'synthetic' | 'unavailable' = 'required';

  async function submitSyntheticChat() {
    state = 'submitting';
    const credential = dashboardCredential;

    try {
      const response = await fetch('/api/dashboard/chat/completions', {
        method: 'POST',
        headers: {
          'content-type': 'application/json',
          'x-routrix-dashboard-auth': credential
        },
        body: JSON.stringify({ requireLogin: true, modelAlias: 'synthetic-e2e' })
      });

      if (response.status === 401) {
        state = 'denied';
        return;
      }
      if (response.status === 503) {
        state = 'unavailable';
        return;
      }
      if (!response.ok) {
        state = 'denied';
        return;
      }

      const result: unknown = await response.json();
      if (
        typeof result === 'object' &&
        result !== null &&
        'synthetic' in result &&
        result.synthetic === true &&
        'provider' in result &&
        result.provider === null
      ) {
        state = 'synthetic';
      } else {
        state = 'denied';
      }
    } catch {
      state = 'unavailable';
    }
  }
</script>

<svelte:head>
  <title>Dashboard chat | Routrix</title>
  <meta name="description" content="Synthetic local dashboard chat compatibility fixture." />
</svelte:head>

<main class="chat-shell">
  <section class="chat-card" aria-labelledby="chat-title">
    <p class="eyebrow">Local compatibility fixture</p>
    <h1 id="chat-title">Dashboard chat</h1>
    <p>This page never enables public chat. Dashboard authentication is required for every request.</p>

    <form on:submit|preventDefault={submitSyntheticChat}>
      <label for="dashboard-credential">Synthetic dashboard credential</label>
      <input
        id="dashboard-credential"
        name="dashboard-credential"
        type="password"
        autocomplete="off"
        bind:value={dashboardCredential}
        required
      />
      <button type="submit" disabled={state === 'submitting'}>
        {state === 'submitting' ? 'Checking…' : 'Run synthetic chat'}
      </button>
    </form>

    <div class="status" role="status" aria-live="polite">
      {#if state === 'required'}
        <strong>Authentication required.</strong> No chat request has been authorized.
      {:else if state === 'denied'}
        <strong>Access denied.</strong> The dashboard credential was not accepted.
      {:else if state === 'unavailable'}
        <strong>Chat unavailable.</strong> Production fixture access is disabled.
      {:else if state === 'synthetic'}
        <strong>Synthetic response confirmed.</strong> No provider was contacted.
      {:else}
        <strong>Checking dashboard access…</strong>
      {/if}
    </div>
  </section>
</main>

<style>
  :global(body) {
    margin: 0;
    min-width: 320px;
    min-height: 100vh;
    color: #e6edf6;
    background:
      radial-gradient(circle at top left, rgba(58, 135, 173, 0.24), transparent 35rem),
      #08111f;
    font-family: ui-sans-serif, system-ui, sans-serif;
  }

  .chat-shell {
    min-height: 100vh;
    display: grid;
    place-items: center;
    padding: 2rem;
  }

  .chat-card {
    width: min(100%, 38rem);
    padding: clamp(1.5rem, 5vw, 3rem);
    border: 1px solid #29415f;
    border-radius: 1rem;
    background: rgba(12, 26, 45, 0.94);
    box-shadow: 0 1.5rem 5rem rgba(0, 0, 0, 0.35);
  }

  .eyebrow {
    margin: 0 0 0.5rem;
    color: #78d4ff;
    font-size: 0.78rem;
    font-weight: 700;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }

  h1 {
    margin: 0;
    font-size: clamp(2rem, 8vw, 3.25rem);
  }

  p {
    color: #b6c7db;
    line-height: 1.6;
  }

  form {
    display: grid;
    gap: 0.75rem;
    margin: 2rem 0 1.25rem;
  }

  label {
    font-weight: 700;
  }

  input,
  button {
    min-height: 2.75rem;
    border-radius: 0.55rem;
    font: inherit;
  }

  input {
    border: 1px solid #526b88;
    padding: 0 0.8rem;
    color: #f5f9ff;
    background: #07101d;
  }

  button {
    border: 0;
    padding: 0 1rem;
    color: #06111d;
    background: #78d4ff;
    font-weight: 800;
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.6;
    cursor: wait;
  }

  .status {
    min-height: 3rem;
    border-left: 0.25rem solid #78d4ff;
    padding: 0.8rem 1rem;
    color: #c8d7e8;
    background: #0a1728;
  }

  .status strong {
    color: #ffffff;
  }
</style>
