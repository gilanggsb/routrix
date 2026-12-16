<script lang="ts">
  import { onMount } from 'svelte';
  import { runFixtureSmoke, type FixtureState } from '../logic/fixture';
  import './FixtureSmokePanel.css';

  let state: FixtureState = $state('ready');
  // The prerendered button is inert until the client hydrates; keep it
  // disabled until then so an early click is not silently lost.
  let hydrated = $state(false);
  onMount(() => {
    hydrated = true;
  });

  async function run() {
    state = 'submitting';
    state = await runFixtureSmoke();
  }
</script>

<main class="fixture-shell rx-dark-page">
  <section>
    <p class="eyebrow">E2E fixture only</p>
    <h1>Dashboard fixture smoke</h1>
    <p>This separately labeled page is compiled only for compatibility testing and never represents production authentication.</p>
    <button onclick={run} disabled={!hydrated || state === 'submitting'}>Run synthetic fixture</button>
    <div role="status">
      {#if state === 'synthetic'}Synthetic response confirmed. No provider was contacted.
      {:else if state === 'denied'}Fixture access denied.
      {:else if state === 'unavailable'}Fixture unavailable.
      {:else}Fixture ready.{/if}
    </div>
  </section>
</main>
