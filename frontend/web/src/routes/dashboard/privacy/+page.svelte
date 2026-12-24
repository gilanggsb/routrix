<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import PrivacyPage from '../../../features/privacy/ui/PrivacyPage.svelte';
</script>

<svelte:head>
  <title>Privacy | Routrix</title>
</svelte:head>

<DashboardShell
  title="Privacy"
  subtitle="Detect secrets and personal data in prompts without storing matched values."
>
  <PrivacyPage />
</DashboardShell>
