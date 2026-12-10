<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import ProvidersPage from '../../../features/providers/ui/ProvidersPage.svelte';
</script>

<svelte:head>
  <title>Providers | Routrix</title>
</svelte:head>

<DashboardShell
  title="Providers &amp; Nodes"
  subtitle="Manage encrypted provider connections, custom nodes, and test outbound targets against SSRF policy."
>
  <ProvidersPage />
</DashboardShell>
