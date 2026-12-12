<script lang="ts">
  import { Waypoints } from '@lucide/svelte';
  import CopyButton from '../../dashboard/components/CopyButton.svelte';

  let endpointUrl = $derived(
    typeof window !== 'undefined' ? `${window.location.origin}/v1` : '/v1'
  );
</script>

<section class="rx-card" aria-labelledby="api-endpoint-heading">
  <div class="keys-card-header">
    <div class="keys-card-title">
      <Waypoints size={18} class="keys-header-icon" />
      <h2 id="api-endpoint-heading">API Endpoint</h2>
    </div>
    <span class="rx-badge">OpenAI &amp; Anthropic Compatible</span>
  </div>

  <div class="endpoint-row">
    <span class="endpoint-pill">Local</span>
    <input
      type="text"
      class="endpoint-input"
      value={endpointUrl}
      readonly
      aria-label="Local API Endpoint URL"
    />
    <CopyButton
      value={endpointUrl}
      title="Copy endpoint URL"
      ariaLabel="Copy endpoint URL"
    />
  </div>
</section>
