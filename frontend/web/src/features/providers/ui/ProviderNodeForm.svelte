<script lang="ts">
  import type { ProviderNode } from '../../../lib/api-client';
  import { buildNodePayload, nodeDraftFromModel } from '../logic/providers-pure';
  import type { ProviderNodePayload } from '../services/providers-api';

  interface Props {
    editing: ProviderNode | null;
    busy: boolean;
    onsubmitNode: (payload: ProviderNodePayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitNode, oncancel }: Props = $props();
  let draft = $state(nodeDraftFromModel(null));

  $effect(() => {
    draft = nodeDraftFromModel(editing);
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsubmitNode(buildNodePayload(draft));
  }
</script>

<section class="rx-card" aria-labelledby="node-form-heading">
  <h2 id="node-form-heading">{editing ? `Edit Node (${editing.id})` : 'Add Provider Node'}</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="node-id">Node ID</label>
      <input id="node-id" type="text" bind:value={draft.id} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="node-type">Node Type</label>
      <input id="node-type" type="text" bind:value={draft.type} required />
    </div>
    <div class="rx-field span-all">
      <label for="node-name">Node Name</label>
      <input id="node-name" type="text" bind:value={draft.name} required />
    </div>
    <div class="rx-field span-all">
      <label for="node-base-url">Node Base URL</label>
      <input id="node-base-url" type="text" bind:value={draft.baseUrl} required />
    </div>
    <div class="rx-field span-all">
      <label for="node-proxy-url">Optional Proxy URL</label>
      <input id="node-proxy-url" type="text" bind:value={draft.proxyUrl} />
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
