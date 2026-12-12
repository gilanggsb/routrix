<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import SettingsPage from '../../../features/settings/ui/SettingsPage.svelte';
</script>

<svelte:head>
  <title>Settings &amp; Backup | Routrix</title>
</svelte:head>

<DashboardShell
  title="Settings &amp; Backup"
  subtitle="Configure routing defaults, check security flags, and export or restore your encrypted database."
>
  <SettingsPage />
</DashboardShell>
