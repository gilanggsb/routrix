<script lang="ts">
  import { RotateCw } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import type { UpdateOutcome } from '../logic/update-apply';

  let { outcome }: { outcome: UpdateOutcome | null } = $props();

  let succeeded = $derived(outcome?.kind === 'succeeded');
</script>

{#if outcome}
  <div class="settings-update-outcome">
    <StatusBanner
      notice={succeeded ? outcome.message : ''}
      errorMsg={succeeded ? '' : outcome.message}
    />
    {#if outcome.command}
      <code class="settings-command">{outcome.command}</code>
    {/if}
    {#if succeeded}
      <Button icon={RotateCw} onclick={() => window.location.reload()}>Reload page</Button>
    {/if}
  </div>
{/if}
