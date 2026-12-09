<script lang="ts">
  import { fixtureChat } from '../../../features/auth/services/fixture-auth';
  let state: 'ready' | 'submitting' | 'synthetic' | 'denied' | 'unavailable' = 'ready';
  async function run() {
    state = 'submitting';
    state = await fixtureChat();
  }
</script>

<svelte:head><title>Fixture smoke | Routrix</title></svelte:head>

<main>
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

<style>
  :global(body) { margin: 0; color: #e6edf6; background: #08111f; font-family: ui-sans-serif, system-ui, sans-serif; }
  main { min-height: 100vh; display: grid; place-items: center; padding: 2rem; }
  section { width: min(100%, 38rem); padding: 3rem; border: 1px solid #29415f; border-radius: 1rem; background: #0c1a2d; }
  .eyebrow { color: #78d4ff; font-weight: 700; text-transform: uppercase; }
  button { min-height: 2.75rem; border: 0; border-radius: 0.55rem; padding: 0 1rem; background: #78d4ff; font-weight: 800; }
  [role='status'] { margin-top: 1rem; padding: 1rem; background: #0a1728; }
</style>
