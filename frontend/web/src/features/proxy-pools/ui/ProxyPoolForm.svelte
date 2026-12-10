<script lang="ts">
  import type { ProxyPool } from '../../../lib/api-client';
  import type { ProxyPoolPayload } from '../services/proxy-pools-api';

  interface Props {
    editing: ProxyPool | null;
    busy: boolean;
    onsubmitPool: (payload: ProxyPoolPayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitPool, oncancel }: Props = $props();
  let poolId = $state('');
  let proxyUrl = $state('https://proxy.example.com:8443');
  let poolPassword = $state('');
  let testStatus = $state('');
  let isActive = $state(true);

  $effect(() => {
    if (editing) {
      poolId = editing.id;
      proxyUrl = typeof editing.data.proxyUrl === 'string' ? editing.data.proxyUrl : '';
      poolPassword = '';
      testStatus = editing.testStatus ?? '';
      isActive = editing.isActive;
    } else {
      poolId = '';
      proxyUrl = 'https://proxy.example.com:8443';
      poolPassword = '';
      testStatus = '';
      isActive = true;
    }
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const secret = poolPassword.trim();
    poolPassword = '';
    const data: Record<string, unknown> = { proxyUrl: proxyUrl.trim() };
    if (secret) data.password = secret;

    await onsubmitPool({
      id: poolId.trim(),
      isActive,
      testStatus: testStatus.trim() || null,
      data
    });
  }
</script>

<section class="rx-card" aria-labelledby="pool-form-heading">
  <h2 id="pool-form-heading">{editing ? `Edit Proxy Pool (${editing.id})` : 'Add Proxy Pool'}</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="pool-id">Pool ID</label>
      <input id="pool-id" type="text" bind:value={poolId} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="pool-status">Test Status Note</label>
      <input id="pool-status" type="text" bind:value={testStatus} placeholder="optional" />
    </div>
    <div class="rx-field span-all">
      <label for="pool-url">Proxy URL (must pass SSRF policy)</label>
      <input id="pool-url" type="text" bind:value={proxyUrl} required />
    </div>
    <div class="rx-field span-all">
      <label for="pool-password">Optional Proxy Password (never echoed back)</label>
      <input
        id="pool-password"
        type="password"
        bind:value={poolPassword}
        placeholder={editing ? 'Re-enter password to retain/update secret' : ''}
      />
    </div>
    <label class="rx-check span-all">
      <input type="checkbox" bind:checked={isActive} />
      <span>Pool active</span>
    </label>
    <div class="rx-actions span-all">
      <button class="rx-btn" type="submit" disabled={busy}>
        {editing ? 'Save Proxy Pool' : 'Create Proxy Pool'}
      </button>
      {#if editing}
        <button class="rx-btn secondary" type="button" onclick={oncancel}>Cancel</button>
      {/if}
    </div>
  </form>
</section>
