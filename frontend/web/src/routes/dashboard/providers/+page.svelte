<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import {
    apiRequest,
    formatApiError,
    type ProviderConnection,
    type ProviderNode
  } from '../../../lib/api-client';
  import './providers.css';

  let connections: ProviderConnection[] = $state([]);
  let nodes: ProviderNode[] = $state([]);
  let loading = $state(true);
  let busy = $state(false);
  let notice = $state('');
  let errorMsg = $state('');

  let editingConnId: string | null = $state(null);
  let connId = $state('');
  let connProvider = $state('openai');
  let connAuthType = $state('apikey');
  let connName = $state('');
  let connBaseUrl = $state('https://api.openai.com/v1');
  let connProxyUrl = $state('');
  let connApiKey = $state('');
  let connPriority = $state(1);
  let connActive = $state(true);

  let editingNodeId: string | null = $state(null);
  let nodeId = $state('');
  let nodeType = $state('openai-compatible');
  let nodeName = $state('');
  let nodeBaseUrl = $state('https://api.openai.com/v1');
  let nodeProxyUrl = $state('');

  let validateUrl = $state('https://api.openai.com/v1');
  let validateResult = $state('');
  let validateError = $state('');

  async function loadAll() {
    loading = true;
    const [connRes, nodeRes] = await Promise.all([
      apiRequest<{ connections: ProviderConnection[] }>('/api/providers'),
      apiRequest<{ nodes: ProviderNode[] }>('/api/provider-nodes')
    ]);
    loading = false;
    if (connRes.ok) connections = connRes.data.connections;
    else errorMsg = formatApiError(connRes);

    if (nodeRes.ok) nodes = nodeRes.data.nodes;
    else if (!errorMsg) errorMsg = formatApiError(nodeRes);
  }

  onMount(() => {
    void loadAll();
  });

  function resetConnForm() {
    editingConnId = null;
    connId = '';
    connProvider = 'openai';
    connAuthType = 'apikey';
    connName = '';
    connBaseUrl = 'https://api.openai.com/v1';
    connProxyUrl = '';
    connApiKey = '';
    connPriority = 1;
    connActive = true;
  }

  function editConnection(item: ProviderConnection) {
    editingConnId = item.id;
    connId = item.id;
    connProvider = item.provider;
    connAuthType = item.authType;
    connName = item.name;
    connBaseUrl = typeof item.data.baseUrl === 'string' ? item.data.baseUrl : '';
    connProxyUrl = typeof item.data.proxyUrl === 'string' ? item.data.proxyUrl : '';
    connApiKey = '';
    connPriority = item.priority;
    connActive = item.isActive;
  }

  async function submitConnection(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    errorMsg = '';
    notice = '';

    const data: Record<string, unknown> = { baseUrl: connBaseUrl.trim() };
    if (connProxyUrl.trim()) data.proxyUrl = connProxyUrl.trim();
    const secret = connApiKey.trim();
    connApiKey = '';
    if (secret) data.apiKey = secret;

    const payload = {
      id: connId.trim(),
      provider: connProvider.trim(),
      authType: connAuthType.trim(),
      name: connName.trim(),
      priority: Number(connPriority) || 1,
      isActive: connActive,
      data
    };

    const res = editingConnId
      ? await apiRequest<{ connection: ProviderConnection }>(
          `/api/providers/${encodeURIComponent(editingConnId)}`,
          { method: 'PUT', body: payload }
        )
      : await apiRequest<{ connection: ProviderConnection }>('/api/providers', {
          method: 'POST',
          body: payload
        });

    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingConnId
      ? `Updated provider connection "${res.data.connection.id}".`
      : `Created provider connection "${res.data.connection.id}".`;
    resetConnForm();
    await loadAll();
  }

  async function removeConnection(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await apiRequest(`/api/providers/${encodeURIComponent(id)}`, { method: 'DELETE' });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted provider connection "${id}".`;
    if (editingConnId === id) resetConnForm();
    await loadAll();
  }

  function resetNodeForm() {
    editingNodeId = null;
    nodeId = '';
    nodeType = 'openai-compatible';
    nodeName = '';
    nodeBaseUrl = 'https://api.openai.com/v1';
    nodeProxyUrl = '';
  }

  function editNode(item: ProviderNode) {
    editingNodeId = item.id;
    nodeId = item.id;
    nodeType = item.type;
    nodeName = item.name;
    nodeBaseUrl = typeof item.data.baseUrl === 'string' ? item.data.baseUrl : '';
    nodeProxyUrl = typeof item.data.proxyUrl === 'string' ? item.data.proxyUrl : '';
  }

  async function submitNode(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    errorMsg = '';
    notice = '';

    const data: Record<string, unknown> = { baseUrl: nodeBaseUrl.trim() };
    if (nodeProxyUrl.trim()) data.proxyUrl = nodeProxyUrl.trim();

    const payload = {
      id: nodeId.trim(),
      type: nodeType.trim(),
      name: nodeName.trim(),
      data
    };

    const res = editingNodeId
      ? await apiRequest<{ node: ProviderNode }>(
          `/api/provider-nodes/${encodeURIComponent(editingNodeId)}`,
          { method: 'PUT', body: payload }
        )
      : await apiRequest<{ node: ProviderNode }>('/api/provider-nodes', {
          method: 'POST',
          body: payload
        });

    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingNodeId
      ? `Updated provider node "${res.data.node.id}".`
      : `Created provider node "${res.data.node.id}".`;
    resetNodeForm();
    await loadAll();
  }

  async function removeNode(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await apiRequest(`/api/provider-nodes/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted provider node "${id}".`;
    if (editingNodeId === id) resetNodeForm();
    await loadAll();
  }

  async function runValidateTarget(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    validateResult = '';
    validateError = '';
    const res = await apiRequest<Record<string, unknown>>('/api/providers/validate', {
      method: 'POST',
      body: { baseUrl: validateUrl.trim() }
    });
    busy = false;
    if (!res.ok) {
      validateError = formatApiError(res);
      return;
    }
    validateResult = JSON.stringify(res.data);
  }
</script>

<svelte:head>
  <title>Providers | Routrix</title>
</svelte:head>

<DashboardShell
  title="Providers &amp; Nodes"
  subtitle="Manage encrypted provider connections, custom nodes, and test outbound targets against SSRF policy."
>
  <div class="providers-page">
    {#if errorMsg}
      <div class="rx-banner error" role="alert">{errorMsg}</div>
    {/if}
    {#if notice}
      <div class="rx-banner success" role="status">{notice}</div>
    {/if}

    <section class="rx-card" aria-labelledby="ssrf-validate-heading">
      <h2 id="ssrf-validate-heading">Outbound Target SSRF Validation</h2>
      <form class="rx-form-grid" onsubmit={runValidateTarget}>
        <div class="rx-field span-all">
          <label for="validate-url">Target Base URL</label>
          <input id="validate-url" type="text" bind:value={validateUrl} required />
        </div>
        <div class="rx-actions span-all">
          <button class="rx-btn" type="submit" disabled={busy}>Validate Target</button>
        </div>
      </form>
      {#if validateError}
        <div class="rx-banner error" role="alert">{validateError}</div>
      {/if}
      {#if validateResult}
        <div class="rx-banner success rx-mono" role="status">{validateResult}</div>
      {/if}
    </section>

    <div class="rx-grid cols-2">
      <section class="rx-card" aria-labelledby="conn-form-heading">
        <h2 id="conn-form-heading">
          {editingConnId ? `Edit Connection (${editingConnId})` : 'Add Provider Connection'}
        </h2>
        <form class="rx-form-grid" onsubmit={submitConnection}>
          <div class="rx-field">
            <label for="conn-id">Connection ID</label>
            <input id="conn-id" type="text" bind:value={connId} disabled={editingConnId !== null} required />
          </div>
          <div class="rx-field">
            <label for="conn-provider">Provider</label>
            <select id="conn-provider" bind:value={connProvider}>
              <option value="openai">openai</option>
              <option value="claude">claude</option>
              <option value="openai-responses">openai-responses</option>
              <option value="openai-compatible">openai-compatible</option>
            </select>
          </div>
          <div class="rx-field">
            <label for="conn-name">Display Name</label>
            <input id="conn-name" type="text" bind:value={connName} required />
          </div>
          <div class="rx-field">
            <label for="conn-priority">Priority</label>
            <input id="conn-priority" type="number" bind:value={connPriority} />
          </div>
          <div class="rx-field span-all">
            <label for="conn-base-url">Upstream Base URL</label>
            <input id="conn-base-url" type="text" bind:value={connBaseUrl} required />
          </div>
          <div class="rx-field">
            <label for="conn-proxy-url">Optional Proxy URL</label>
            <input id="conn-proxy-url" type="text" bind:value={connProxyUrl} />
          </div>
          <div class="rx-field">
            <label for="conn-api-key">Provider API Key (stored encrypted, never echoed)</label>
            <input
              id="conn-api-key"
              type="password"
              bind:value={connApiKey}
              placeholder={editingConnId ? 'Enter new key' : 'sk-...'}
              required={editingConnId === null}
            />
          </div>
          <label class="rx-check span-all">
            <input type="checkbox" bind:checked={connActive} />
            <span>Connection active</span>
          </label>
          <div class="rx-actions span-all">
            <button class="rx-btn" type="submit" disabled={busy}>
              {editingConnId ? 'Save Connection' : 'Create Connection'}
            </button>
            {#if editingConnId}
              <button class="rx-btn secondary" type="button" onclick={resetConnForm}>Cancel</button>
            {/if}
          </div>
        </form>
      </section>

      <section class="rx-card" aria-labelledby="node-form-heading">
        <h2 id="node-form-heading">
          {editingNodeId ? `Edit Node (${editingNodeId})` : 'Add Provider Node'}
        </h2>
        <form class="rx-form-grid" onsubmit={submitNode}>
          <div class="rx-field">
            <label for="node-id">Node ID</label>
            <input id="node-id" type="text" bind:value={nodeId} disabled={editingNodeId !== null} required />
          </div>
          <div class="rx-field">
            <label for="node-type">Node Type</label>
            <input id="node-type" type="text" bind:value={nodeType} required />
          </div>
          <div class="rx-field span-all">
            <label for="node-name">Node Name</label>
            <input id="node-name" type="text" bind:value={nodeName} required />
          </div>
          <div class="rx-field span-all">
            <label for="node-base-url">Node Base URL</label>
            <input id="node-base-url" type="text" bind:value={nodeBaseUrl} required />
          </div>
          <div class="rx-field span-all">
            <label for="node-proxy-url">Optional Proxy URL</label>
            <input id="node-proxy-url" type="text" bind:value={nodeProxyUrl} />
          </div>
          <div class="rx-actions span-all">
            <button class="rx-btn" type="submit" disabled={busy}>
              {editingNodeId ? 'Save Node' : 'Create Node'}
            </button>
            {#if editingNodeId}
              <button class="rx-btn secondary" type="button" onclick={resetNodeForm}>Cancel</button>
            {/if}
          </div>
        </form>
      </section>
    </div>

    <section class="rx-card" aria-labelledby="conn-list-heading">
      <h2 id="conn-list-heading">Provider Connections</h2>
      {#if loading}
        <p class="rx-muted">Loading provider connections…</p>
      {:else if connections.length === 0}
        <p class="rx-muted">No provider connections configured.</p>
      {:else}
        <div class="rx-table-wrap">
          <table class="rx-table">
            <thead>
              <tr>
                <th>ID</th>
                <th>Name</th>
                <th>Provider</th>
                <th>Base URL</th>
                <th>Credentials</th>
                <th>Status</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {#each connections as item}
                <tr>
                  <td class="rx-mono">{item.id}</td>
                  <td>{item.name}</td>
                  <td><span class="rx-badge">{item.provider}</span></td>
                  <td class="rx-mono">{item.data.baseUrl ?? '-'}</td>
                  <td>
                    <div class="secret-list">
                      {#if item.data.apiKey}
                        <span class="rx-badge redacted">apiKey: {item.data.apiKey}</span>
                      {/if}
                      {#if item.data.accessToken}
                        <span class="rx-badge redacted">token: {item.data.accessToken}</span>
                      {/if}
                    </div>
                  </td>
                  <td>
                    <span class="rx-badge" class:ok={item.isActive} class:off={!item.isActive}>
                      {item.isActive ? 'active' : 'disabled'}
                    </span>
                  </td>
                  <td>
                    <div class="node-actions">
                      <button class="rx-btn secondary small" type="button" onclick={() => editConnection(item)}>
                        Edit
                      </button>
                      <button class="rx-btn danger small" type="button" onclick={() => removeConnection(item.id)}>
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

    <section class="rx-card" aria-labelledby="node-list-heading">
      <h2 id="node-list-heading">Provider Nodes</h2>
      {#if loading}
        <p class="rx-muted">Loading provider nodes…</p>
      {:else if nodes.length === 0}
        <p class="rx-muted">No provider nodes configured.</p>
      {:else}
        <div class="rx-table-wrap">
          <table class="rx-table">
            <thead>
              <tr>
                <th>ID</th>
                <th>Name</th>
                <th>Type</th>
                <th>Base URL</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {#each nodes as node}
                <tr>
                  <td class="rx-mono">{node.id}</td>
                  <td>{node.name}</td>
                  <td><span class="rx-badge">{node.type}</span></td>
                  <td class="rx-mono">{node.data.baseUrl ?? '-'}</td>
                  <td>
                    <div class="node-actions">
                      <button class="rx-btn secondary small" type="button" onclick={() => editNode(node)}>
                        Edit
                      </button>
                      <button class="rx-btn danger small" type="button" onclick={() => removeNode(node.id)}>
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
