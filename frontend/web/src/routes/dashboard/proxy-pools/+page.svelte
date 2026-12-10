<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import ProxyPoolsPage from '../../../features/proxy-pools/ui/ProxyPoolsPage.svelte';
</script>

<svelte:head>
  <title>Proxy Pools | Routrix</title>
</svelte:head>

<DashboardShell
  title="Proxy Pools"
  subtitle="Configure SSRF-validated outbound proxy pools with redacted secret projection."
>
  <ProxyPoolsPage />
</DashboardShell>
