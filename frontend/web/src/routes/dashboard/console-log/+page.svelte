<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import ConsoleLogPage from '../../../features/console-log/ui/ConsoleLogPage.svelte';
</script>

<svelte:head>
  <title>Console Log | Routrix</title>
</svelte:head>

<DashboardShell
  title="Console Log"
  subtitle="Live, redacted server log lines with level filter, search, and request tracing."
>
  <ConsoleLogPage />
</DashboardShell>
