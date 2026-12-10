<script lang="ts">
  interface Props {
    requireLogin: boolean;
    mitmSudoConfigured: boolean;
    settingsJsonText: string;
    loading: boolean;
    busy: boolean;
    onsave: (nextJsonText: string) => Promise<void>;
  }

  let {
    requireLogin,
    mitmSudoConfigured,
    settingsJsonText,
    loading,
    busy,
    onsave
  }: Props = $props();
  let draftText = $state('{}');

  $effect(() => {
    draftText = settingsJsonText;
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsave(draftText);
  }
</script>

<section class="rx-card" aria-labelledby="settings-heading">
  <h2 id="settings-heading">Projected Server Settings</h2>
  <div class="security-flags">
    <span class="rx-badge ok">requireLogin: {String(requireLogin)}</span>
    <span class="rx-badge redacted">mitmSudoConfigured: {String(mitmSudoConfigured)}</span>
  </div>
  {#if loading}
    <p class="rx-muted">Loading settings…</p>
  {:else}
    <form class="rx-form-grid" onsubmit={handleSubmit}>
      <div class="rx-field span-all">
        <label for="settings-json">Settings JSON (non-secret fields)</label>
        <textarea id="settings-json" bind:value={draftText}></textarea>
      </div>
      <div class="rx-actions span-all">
        <button class="rx-btn" type="submit" disabled={busy}>Save Settings</button>
      </div>
    </form>
  {/if}
</section>
