<script lang="ts">
  import { ShieldCheck } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import { createActionState, isPending } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { validateTargetAction } from '../logic/providers';

  let validateUrl = $state('https://api.openai.com/v1');
  let ui = $state(createActionState());

  async function onSubmit(event: SubmitEvent) {
    event.preventDefault();
    await validateTargetAction(ui, validateUrl);
  }
</script>

<section class="rx-card ssrf-bar-card" aria-labelledby="ssrf-validate-heading">
  <div class="card-header-bar compact">
    <div class="card-header-title">
      <ShieldCheck size={18} class="card-header-icon" />
      <h2 id="ssrf-validate-heading">Outbound Target SSRF Validation</h2>
    </div>
  </div>

  <form class="ssrf-inline-form" onsubmit={onSubmit}>
    <label class="ssrf-pill-label" for="validate-url">Target URL</label>
    <input
      id="validate-url"
      class="ssrf-url-input"
      type="text"
      bind:value={validateUrl}
      aria-label="Target Base URL"
      required
    />
    <Button
      size="sm"
      type="submit"
      loading={isPending(ui, 'validate:target')}
      loadingLabel="Validating…"
    >
      Validate Target
    </Button>
  </form>

  <StatusBanner errorMsg={ui.errorMsg} />
  {#if ui.notice}
    <div class="rx-banner success rx-mono" role="status">{ui.notice}</div>
  {/if}
</section>
