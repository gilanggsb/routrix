<script lang="ts">
  import type { ProviderNode } from '../../../lib/api-client';
  import { buildNodePayload, nodeDraftFromModel } from '../logic/providers-pure';
  import type { ProviderNodePayload } from '../services/providers-api';

  interface Props {
    editing: ProviderNode | null;
    defaultType?: 'openai-compatible' | 'anthropic-compatible';
    busy: boolean;
    onsubmitNode: (payload: ProviderNodePayload) => Promise<void>;
    oncancel: () => void;
  }

  const NODE_TYPES = ['openai-compatible', 'anthropic-compatible'];

  let {
    editing,
    defaultType = 'openai-compatible',
    busy,
    onsubmitNode,
    oncancel
  }: Props = $props();

  let draft = $state(nodeDraftFromModel(null, 'openai-compatible'));

  $effect(() => {
    draft = nodeDraftFromModel(editing, defaultType);
  });

  let typeOptions = $derived(
    NODE_TYPES.includes(draft.type) || !draft.type ? NODE_TYPES : [draft.type, ...NODE_TYPES]
  );

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsubmitNode(buildNodePayload(draft));
  }
</script>

<form class="rx-form-grid" onsubmit={handleSubmit}>
  <div class="rx-field">
    <label for="node-name">Node Name</label>
    <input id="node-name" type="text" bind:value={draft.name} placeholder="Weize Router" required />
  </div>
  <div class="rx-field">
    <label for="node-type">Node Type</label>
    <select id="node-type" bind:value={draft.type}>
      {#each typeOptions as option}
        <option value={option}>{option}</option>
      {/each}
    </select>
  </div>
  <div class="rx-field">
    <label for="node-prefix">Prefix (optional)</label>
    <input id="node-prefix" type="text" bind:value={draft.prefix} placeholder="weize" />
  </div>
  <div class="rx-field">
    <label for="node-proxy-url">Optional Proxy URL</label>
    <input id="node-proxy-url" type="text" bind:value={draft.proxyUrl} placeholder="https://proxy..." />
  </div>
  <div class="rx-field span-all">
    <label for="node-base-url">Node Base URL</label>
    <input id="node-base-url" type="text" bind:value={draft.baseUrl} required />
  </div>
  <div class="rx-actions span-all">
    <button class="rx-btn" type="submit" disabled={busy}>
      {editing ? 'Save Node' : 'Create Node'}
    </button>
    <button class="rx-btn secondary" type="button" onclick={oncancel}>Cancel</button>
  </div>
</form>
