<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { onMount } from 'svelte';
  import { runFixtureSmoke, type FixtureState } from '../logic/fixture';
  import './FixtureSmokePanel.css';

  let fixtureState: FixtureState = $state('ready');
  // The prerendered button is inert until the client hydrates; keep it
  // disabled until then so an early click is not silently lost.
  let hydrated = $state(false);
  onMount(() => {
    hydrated = true;
  });

  async function run() {
    fixtureState = 'submitting';
    fixtureState = await runFixtureSmoke();
  }
</script>

<main class="fixture-shell rx-dark-page">
  <section>
    <p class="eyebrow">E2E fixture only</p>
    <h1>Dashboard fixture smoke</h1>
    <p>This separately labeled page is compiled only for compatibility testing and never represents production authentication.</p>
    <Button unstyled onclick={run} disabled={!hydrated || fixtureState === 'submitting'}>Run synthetic fixture</Button>
    <div role="status">
      {#if fixtureState === 'synthetic'}Synthetic response confirmed. No provider was contacted.
      {:else if fixtureState === 'denied'}Fixture access denied.
      {:else if fixtureState === 'unavailable'}Fixture unavailable.
      {:else}Fixture ready.{/if}
    </div>
  </section>
</main>
