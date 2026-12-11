<script lang="ts">
  import { Check, Copy, Waypoints } from '@lucide/svelte';

  let endpointUrl = $derived(
    typeof window !== 'undefined' ? `${window.location.origin}/v1` : '/v1'
  );
  let copied = $state(false);

  async function copyEndpoint() {
    try {
      await navigator.clipboard?.writeText(endpointUrl);
    } catch {
      // Ignore clipboard failures in restricted contexts
    }
    copied = true;
    setTimeout(() => {
      copied = false;
    }, 1500);
  }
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
    <button
      type="button"
      class="rx-icon-btn"
      title={copied ? 'Copied!' : 'Copy endpoint URL'}
      aria-label="Copy endpoint URL"
      onclick={() => void copyEndpoint()}
    >
      {#if copied}
        <Check size={17} />
      {:else}
        <Copy size={17} />
      {/if}
    </button>
  </div>
</section>
