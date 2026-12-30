<script lang="ts">
  import Button from '../components/Button.svelte';
  import type { PrivacyApproval } from '../logic/chat';

  interface Props {
    approval: PrivacyApproval;
    /** A request is pending, so the approval cannot be answered now. */
    busy: boolean;
    onanswer: (allow: boolean) => void;
  }

  let { approval, busy, onanswer }: Props = $props();
</script>

<div class="usage-approval" role="group" aria-label="Privacy change request">
  <p class="usage-approval-title">Change privacy settings?</p>
  <ul class="privacy-changes">
    {#each approval.changes as change (change.field)}
      <li class:usage-tool-error={change.weakens}>
        <code>{change.field}</code>: {change.before} -&gt; {change.after}{change.weakens ? ' (weaker)' : ''}
      </li>
    {/each}
  </ul>
  {#if approval.weakens}
    <p class="reply-note usage-tool-error" role="alert">
      Warning: this change weakens your privacy protection.
    </p>
  {/if}
  <div class="usage-approval-actions">
    <Button variant="secondary" size="sm" class="usage-share" disabled={busy} onclick={() => onanswer(true)}>
      Allow
    </Button>
    <Button variant="secondary" size="sm" disabled={busy} onclick={() => onanswer(false)}>Deny</Button>
  </div>
</div>
