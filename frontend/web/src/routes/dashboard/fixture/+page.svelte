<script lang="ts">
  import { fixtureChat } from '../../../features/auth/services/fixture-auth';
  import './fixture.css';
  let state: 'ready' | 'submitting' | 'synthetic' | 'denied' | 'unavailable' = 'ready';
  async function run() {
    state = 'submitting';
    state = await fixtureChat();
  }
</script>

<svelte:head><title>Fixture smoke | Routrix</title></svelte:head>

<main class="fixture-shell rx-dark-page">
  <section>
    <p class="eyebrow">E2E fixture only</p>
    <h1>Dashboard fixture smoke</h1>
    <p>This separately labeled page is compiled only for compatibility testing and never represents production authentication.</p>
    <button onclick={run} disabled={state === 'submitting'}>Run synthetic fixture</button>
    <div role="status">
      {#if state === 'synthetic'}Synthetic response confirmed. No provider was contacted.
      {:else if state === 'denied'}Fixture access denied.
      {:else if state === 'unavailable'}Fixture unavailable.
      {:else}Fixture ready.{/if}
    </div>
  </section>
</main>
