<script lang="ts">
  import DashboardShell from '../../features/dashboard/components/DashboardShell.svelte';
  import DashboardOverview from '../../features/dashboard/ui/DashboardOverview.svelte';
</script>

<svelte:head>
  <title>Overview | Routrix</title>
</svelte:head>

<DashboardShell
  title="Core Overview"
  subtitle="Authenticated management summary across providers, keys, routing aliases, proxy pools, and metered usage."
>
  <DashboardOverview />
</DashboardShell>
