<script lang="ts">
  import type { ProviderNode } from '../../../lib/api-client';
  import type { ProviderNodePayload } from '../services/providers-api';

  interface Props {
    editing: ProviderNode | null;
    busy: boolean;
    onsubmitNode: (payload: ProviderNodePayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitNode, oncancel }: Props = $props();

  let nodeId = $state('');
  let nodeType = $state('openai-compatible');
  let nodeName = $state('');
  let nodeBaseUrl = $state('https://api.openai.com/v1');
  let nodeProxyUrl = $state('');

  $effect(() => {
    if (editing) {
      nodeId = editing.id;
      nodeType = editing.type;
      nodeName = editing.name;
      nodeBaseUrl = typeof editing.data.baseUrl === 'string' ? editing.data.baseUrl : '';
      nodeProxyUrl = typeof editing.data.proxyUrl === 'string' ? editing.data.proxyUrl : '';
    } else {
      nodeId = '';
      nodeType = 'openai-compatible';
      nodeName = '';
      nodeBaseUrl = 'https://api.openai.com/v1';
      nodeProxyUrl = '';
    }
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const data: Record<string, unknown> = { baseUrl: nodeBaseUrl.trim() };
    if (nodeProxyUrl.trim()) data.proxyUrl = nodeProxyUrl.trim();

    await onsubmitNode({
      id: nodeId.trim(),
      type: nodeType.trim(),
      name: nodeName.trim(),
      data
    });
  }
</script>

<section class="rx-card" aria-labelledby="node-form-heading">
  <h2 id="node-form-heading">{editing ? `Edit Node (${editing.id})` : 'Add Provider Node'}</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="node-id">Node ID</label>
      <input id="node-id" type="text" bind:value={nodeId} disabled={editing !== null} required />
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
        {editing ? 'Save Node' : 'Create Node'}
      </button>
      {#if editing}
        <button class="rx-btn secondary" type="button" onclick={oncancel}>Cancel</button>
      {/if}
    </div>
  </form>
</section>
