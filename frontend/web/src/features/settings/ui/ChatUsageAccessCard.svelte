<script lang="ts">
  import { BarChart3, Save } from '@lucide/svelte';

  interface Props {
    enabled: boolean;
    loading: boolean;
    busy: boolean;
    onsave: (enabled: boolean) => Promise<boolean>;
  }

  let { enabled: savedEnabled, loading, busy, onsave }: Props = $props();

  let enabled = $state(false);

  $effect(() => {
    enabled = savedEnabled;
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsave(enabled);
  }
</script>

<section class="rx-card" aria-labelledby="chat-usage-access-heading">
  <div class="settings-card-header">
    <div class="settings-card-title">
      <BarChart3 size={18} class="settings-card-icon" />
      <div>
        <h2 id="chat-usage-access-heading">Local Chat Usage Access</h2>
        <p class="rx-muted settings-subtitle">
          Let Local Chat read usage totals and breakdowns when you attach Usage to a chat.
        </p>
      </div>
    </div>

    <div class="security-flags" aria-label="Chat usage access status">
      <span class="rx-badge" class:ok={savedEnabled} class:off={!savedEnabled}>
        <span>Usage access: {savedEnabled ? 'On' : 'Off'}</span>
      </span>
    </div>
  </div>

  {#if loading}
    <p class="rx-muted">Loading settings…</p>
  {:else}
    <form class="settings-form" onsubmit={handleSubmit}>
      <div class="rx-field">
        <label for="chat-usage-access">Usage tool</label>
        <select
          id="chat-usage-access"
          value={enabled ? 'enabled' : 'disabled'}
          onchange={(e) => (enabled = (e.currentTarget as HTMLSelectElement).value === 'enabled')}
          disabled={busy}
        >
          <option value="disabled">Disabled (Default) — chat cannot read usage</option>
          <option value="enabled">Enabled — allow an attach button in Local Chat</option>
        </select>
        <span class="rx-field-hint">
          Key and connection IDs are replaced by aliases, and error bodies are never sent. Usage summaries still go to the model provider you chat with.
        </span>
      </div>

      <div class="rx-actions">
        <button class="rx-btn" type="submit" disabled={busy}>
          <Save size={15} />
          <span>Save Usage Access</span>
        </button>
      </div>
    </form>
  {/if}
</section>
