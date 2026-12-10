<script lang="ts">
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { validateTargetAction } from '../logic/providers';

  interface Props {
    busy: boolean;
  }

  let { busy }: Props = $props();
  let validateUrl = $state('https://api.openai.com/v1');
  let ui = $state(createActionState());

  async function onSubmit(event: SubmitEvent) {
    event.preventDefault();
    await validateTargetAction(ui, validateUrl);
  }
</script>

<section class="rx-card" aria-labelledby="ssrf-validate-heading">
  <h2 id="ssrf-validate-heading">Outbound Target SSRF Validation</h2>
  <form class="rx-form-grid" onsubmit={onSubmit}>
    <div class="rx-field span-all">
      <label for="validate-url">Target Base URL</label>
      <input id="validate-url" type="text" bind:value={validateUrl} required />
    </div>
    <div class="rx-actions span-all">
      <button class="rx-btn" type="submit" disabled={busy || ui.busy}>Validate Target</button>
    </div>
  </form>
  <StatusBanner errorMsg={ui.errorMsg} />
  {#if ui.notice}
    <div class="rx-banner success rx-mono" role="status">{ui.notice}</div>
  {/if}
</section>
