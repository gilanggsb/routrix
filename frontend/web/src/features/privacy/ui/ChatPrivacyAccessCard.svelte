<script lang="ts">
  import { ShieldCheck } from '@lucide/svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { APP_ROUTES } from '../../../lib/routes';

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

<section class="rx-card privacy-access" aria-labelledby="chat-privacy-access-heading">
  <div class="privacy-access-row">
    <ShieldCheck size={18} class="privacy-access-icon" />
    <div class="privacy-access-text">
      <h2 id="chat-privacy-access-heading">Playground access</h2>
    </div>
    {#if busy || pending !== null}
      <span class="rx-muted privacy-access-state" role="status">Saving…</span>
    {:else if loading}
      <span class="rx-muted privacy-access-state" role="status">Loading…</span>
    {/if}
    <PillToggle
      checked={pending ?? enabled}
      disabled={loading || busy || pending !== null || loadError !== ''}
      label="Playground access"
      ontoggle={handleToggle}
    />
  </div>

  <div class="privacy-access-footer">
    <details class="rx-muted privacy-access-help">
      <summary>What can the assistant do?</summary>
      <ul>
        <li>It explains these settings when you attach Privacy to a chat.</li>
        <li>
          It can read your mode, the action for each type, and how many custom rules and allowed
          values you have. It never reads their text. Your AI provider receives this.
        </li>
        <li>It can suggest a change. A change always needs your Allow.</li>
        <li>It can never turn the firewall off.</li>
      </ul>
    </details>
    <a class="privacy-access-link" href={APP_ROUTES.playground}>Ask in Playground</a>
  </div>

  <StatusBanner errorMsg={loadError || errorMsg} {notice} />
</section>

<style>
  .privacy-access {
    display: grid;
    gap: 0.75rem;
  }

  .privacy-access-row {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }

  .privacy-access-row :global(.privacy-access-icon) {
    flex-shrink: 0;
    color: var(--rx-accent);
  }

  .privacy-access-text {
    flex: 1;
    min-width: 0;
  }

  .privacy-access-text h2 {
    margin: 0;
  }

  .privacy-access-state {
    font-size: 0.76rem;
  }

  .privacy-access-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: 0.5rem 1rem;
    font-size: 0.85rem;
  }

  .privacy-access-help {
    min-width: 0;
  }

  .privacy-access-help summary {
    cursor: pointer;
  }

  .privacy-access-help ul {
    margin: 0.5rem 0 0;
    padding-left: 1.2rem;
  }
</style>
