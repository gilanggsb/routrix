<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import UsagePage from '../../../features/usage/ui/UsagePage.svelte';
</script>

<svelte:head>
  <title>Usage &amp; Details | Routrix</title>
</svelte:head>

<DashboardShell
  title="Usage &amp; Redacted Request Details"
  subtitle="SQLite usage rollup, call history, and recursively scrubbed request detail records."
>
  <UsagePage />
</DashboardShell>
