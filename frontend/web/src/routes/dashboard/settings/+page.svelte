<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import SettingsPage from '../../../features/settings/ui/SettingsPage.svelte';
</script>

<svelte:head>
  <title>Settings &amp; Database | Routrix</title>
</svelte:head>

<DashboardShell
  title="Settings &amp; Database Recovery"
  subtitle="Manage projected settings and execute strict password re-authenticated SQLite export/import."
>
  <SettingsPage />
</DashboardShell>
