<script lang="ts">
  import type { ProxyPool } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import { buildProxyPoolPayload, poolDraftFromModel } from '../logic/proxy-pools-pure';
  import type { ProxyPoolPayload } from '../services/proxy-pools-api';

  interface Props {
    editing: ProxyPool | null;
    saving: boolean;
    onsubmitPool: (payload: ProxyPoolPayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, saving, onsubmitPool, oncancel }: Props = $props();
  let draft = $state(poolDraftFromModel(null));

  $effect(() => {
    draft = poolDraftFromModel(editing);
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const secret = draft.password;
    draft.password = '';
    await onsubmitPool(buildProxyPoolPayload(draft, secret));
  }
</script>

<section class="rx-card" aria-labelledby="pool-form-heading">
  <h2 id="pool-form-heading">{editing ? `Edit Proxy Pool (${editing.id})` : 'Add Proxy Pool'}</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="pool-id">Pool ID</label>
      <input id="pool-id" type="text" bind:value={draft.id} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="pool-status">Test Status Note</label>
      <input id="pool-status" type="text" bind:value={draft.testStatus} placeholder="optional" />
    </div>
    <div class="rx-field span-all">
      <label for="pool-url">Proxy URL (must pass SSRF policy)</label>
      <input id="pool-url" type="text" bind:value={draft.proxyUrl} required />
    </div>
    <div class="rx-field span-all">
      <label for="pool-password">Optional Proxy Password (never echoed back)</label>
      <input
        id="pool-password"
        type="password"
        bind:value={draft.password}
        placeholder={editing ? 'Leave blank to keep existing password' : ''}
      />
    </div>
    <label class="rx-check span-all">
      <input type="checkbox" bind:checked={draft.isActive} />
      <span>Pool active</span>
    </label>
    <div class="rx-actions span-all">
      <Button type="submit" loading={saving} loadingLabel="Saving…">
        {editing ? 'Save Proxy Pool' : 'Create Proxy Pool'}
      </Button>
      {#if editing}
        <Button variant="secondary" onclick={oncancel}>Cancel</Button>
      {/if}
    </div>
  </form>
</section>
