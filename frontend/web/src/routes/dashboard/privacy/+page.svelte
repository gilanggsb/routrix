<script lang="ts">
  import { FlaskConical } from '@lucide/svelte';
  import Button from '../../../features/dashboard/components/Button.svelte';
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import PrivacyPage from '../../../features/privacy/ui/PrivacyPage.svelte';
  import { TRY_IT_BUTTON_ID, tryIt } from '../../../features/privacy/state/try-it-state.svelte';
</script>

<svelte:head>
  <title>Privacy | Routrix</title>
</svelte:head>

{#snippet headerActions()}
  <Button
    variant="secondary"
    icon={FlaskConical}
    id={TRY_IT_BUTTON_ID}
    aria-haspopup="dialog"
    onclick={() => (tryIt.open = true)}
  >
    Try it
  </Button>
{/snippet}

<DashboardShell
  title="Privacy"
  subtitle="Detect secrets and personal data in prompts without storing matched values."
  {headerActions}
>
  <PrivacyPage />
</DashboardShell>
