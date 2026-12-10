<script lang="ts">
  import { formatApiError } from '../../../lib/api-client';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { validateOutboundTarget } from '../services/providers-api';

  interface Props {
    busy: boolean;
  }

  let { busy }: Props = $props();
  let validateUrl = $state('https://api.openai.com/v1');
  let validateResult = $state('');
  let validateError = $state('');
  let validating = $state(false);

  async function onSubmit(event: SubmitEvent) {
    event.preventDefault();
    validating = true;
    validateResult = '';
    validateError = '';
    const res = await validateOutboundTarget(validateUrl.trim());
    validating = false;
    if (!res.ok) {
      validateError = formatApiError(res);
      return;
    }
    validateResult = JSON.stringify(res.data);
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
      <button class="rx-btn" type="submit" disabled={busy || validating}>Validate Target</button>
    </div>
  </form>
  <StatusBanner errorMsg={validateError} />
  {#if validateResult}
    <div class="rx-banner success rx-mono" role="status">{validateResult}</div>
  {/if}
</section>
