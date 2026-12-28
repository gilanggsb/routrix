<script lang="ts">
  import { BarChart3 } from '@lucide/svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';

  interface Props {
    enabled: boolean;
    loading: boolean;
    busy: boolean;
    loadError: string;
    errorMsg: string;
    notice: string;
    onsave: (enabled: boolean) => Promise<boolean>;
  }

  let { enabled, loading, busy, loadError, errorMsg, notice, onsave }: Props = $props();

  /** Value being saved; null shows the saved value, so a failed save reverts. */
  let pending = $state<boolean | null>(null);

  async function handleToggle(next: boolean) {
    pending = next;
    try {
      await onsave(next);
    } finally {
      pending = null;
    }
  }
</script>

<section class="rx-card usage-access" aria-labelledby="chat-usage-access-heading">
  <div class="usage-access-row">
    <BarChart3 size={18} class="usage-access-icon" />
    <div class="usage-access-text">
      <h2 id="chat-usage-access-heading">Local Chat access</h2>
      <p class="rx-muted">
        Lets Local Chat read usage totals when you attach Usage to a chat. IDs are hidden; error bodies need your OK.
      </p>
    </div>
    {#if busy || pending !== null}
      <span class="rx-muted usage-access-state" role="status">Saving…</span>
    {:else if loading}
      <span class="rx-muted usage-access-state" role="status">Loading…</span>
    {/if}
    <PillToggle
      checked={pending ?? enabled}
      disabled={loading || busy || pending !== null || loadError !== ''}
      label="Local Chat access"
      ontoggle={handleToggle}
    />
  </div>

  <StatusBanner errorMsg={loadError || errorMsg} {notice} />
</section>
