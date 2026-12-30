<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import LiveMonitoringPage from '../../../features/live-monitoring/ui/LiveMonitoringPage.svelte';
</script>

<svelte:head><title>Live monitoring | Routrix</title></svelte:head>

<DashboardShell title="Live monitoring" subtitle="A clear view of gateway activity, as it happens.">
  <LiveMonitoringPage />
</DashboardShell>
