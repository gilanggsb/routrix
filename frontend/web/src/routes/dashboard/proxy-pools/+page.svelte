<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import { apiRequest, formatApiError, type ProxyPool } from '../../../lib/api-client';
  import './proxy-pools.css';

  let pools: ProxyPool[] = $state([]);
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  let editingId: string | null = $state(null);
  let poolId = $state('');
  let proxyUrl = $state('https://proxy.example.com:8443');
  let poolPassword = $state('');
  let testStatus = $state('');
  let isActive = $state(true);

  async function loadPools() {
    loading = true;
    const res = await apiRequest<{ proxyPools: ProxyPool[] }>('/api/proxy-pools');
    loading = false;
    if (res.ok) pools = res.data.proxyPools;
    else errorMsg = formatApiError(res);
  }

  onMount(() => {
    void loadPools();
  });

  function resetForm() {
    editingId = null;
    poolId = '';
    proxyUrl = 'https://proxy.example.com:8443';
    poolPassword = '';
    testStatus = '';
    isActive = true;
  }

  function startEdit(item: ProxyPool) {
    editingId = item.id;
    poolId = item.id;
    proxyUrl = typeof item.data.proxyUrl === 'string' ? item.data.proxyUrl : '';
    poolPassword = '';
    testStatus = item.testStatus ?? '';
    isActive = item.isActive;
  }

  async function submitPool(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    errorMsg = '';
    notice = '';

    const secret = poolPassword.trim();
    poolPassword = '';
    const data: Record<string, unknown> = { proxyUrl: proxyUrl.trim() };
    if (secret) data.password = secret;

    const payload = {
      id: poolId.trim(),
      isActive,
      testStatus: testStatus.trim() || null,
      data
    };

    const res = editingId
      ? await apiRequest<{ proxyPool: ProxyPool }>(
          `/api/proxy-pools/${encodeURIComponent(editingId)}`,
          { method: 'PUT', body: payload }
        )
      : await apiRequest<{ proxyPool: ProxyPool }>('/api/proxy-pools', {
          method: 'POST',
          body: payload
        });

    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingId
      ? `Updated proxy pool "${res.data.proxyPool.id}".`
      : `Created proxy pool "${res.data.proxyPool.id}".`;
    resetForm();
    await loadPools();
  }

  async function removePool(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await apiRequest(`/api/proxy-pools/${encodeURIComponent(id)}`, { method: 'DELETE' });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted proxy pool "${id}".`;
    if (editingId === id) resetForm();
    await loadPools();
  }
</script>

<svelte:head>
  <title>Proxy Pools | Routrix</title>
</svelte:head>

<DashboardShell
  title="Proxy Pools"
  subtitle="Configure SSRF-validated outbound proxy pools with redacted secret projection."
>
  <div class="proxy-pools-page">
    {#if errorMsg}
      <div class="rx-banner error" role="alert">{errorMsg}</div>
    {/if}
    {#if notice}
      <div class="rx-banner success" role="status">{notice}</div>
    {/if}

    <section class="rx-card" aria-labelledby="pool-form-heading">
      <h2 id="pool-form-heading">{editingId ? `Edit Proxy Pool (${editingId})` : 'Add Proxy Pool'}</h2>
      <form class="rx-form-grid" onsubmit={submitPool}>
        <div class="rx-field">
          <label for="pool-id">Pool ID</label>
          <input id="pool-id" type="text" bind:value={poolId} disabled={editingId !== null} required />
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
          <input id="pool-password" type="password" bind:value={poolPassword} />
        </div>
        <label class="rx-check span-all">
          <input type="checkbox" bind:checked={isActive} />
          <span>Pool active</span>
        </label>
        <div class="rx-actions span-all">
          <button class="rx-btn" type="submit" disabled={busy}>
            {editingId ? 'Save Proxy Pool' : 'Create Proxy Pool'}
          </button>
          {#if editingId}
            <button class="rx-btn secondary" type="button" onclick={resetForm}>Cancel</button>
          {/if}
        </div>
      </form>
    </section>

    <section class="rx-card" aria-labelledby="pool-list-heading">
      <h2 id="pool-list-heading">Configured Proxy Pools</h2>
      {#if loading}
        <p class="rx-muted">Loading proxy pools…</p>
      {:else if pools.length === 0}
        <p class="rx-muted">No proxy pools configured.</p>
      {:else}
        <div class="rx-table-wrap">
          <table class="rx-table">
            <thead>
              <tr>
                <th>ID</th>
                <th>Proxy URL</th>
                <th>Credentials</th>
                <th>Status</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {#each pools as item}
                <tr>
                  <td class="rx-mono">{item.id}</td>
                  <td class="rx-mono">{item.data.proxyUrl ?? '-'}</td>
                  <td>
                    {#if item.data.password}
                      <span class="rx-badge redacted">password: {item.data.password}</span>
                    {:else}
                      <span class="rx-muted">none</span>
                    {/if}
                  </td>
                  <td>
                    <span class="rx-badge" class:ok={item.isActive} class:off={!item.isActive}>
                      {item.isActive ? 'active' : 'disabled'}
                    </span>
                  </td>
                  <td>
                    <div class="pool-actions">
                      <button class="rx-btn secondary small" type="button" onclick={() => startEdit(item)}>
                        Edit
                      </button>
                      <button class="rx-btn danger small" type="button" onclick={() => removePool(item.id)}>
                        Delete
                      </button>
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>
  </div>
</DashboardShell>
