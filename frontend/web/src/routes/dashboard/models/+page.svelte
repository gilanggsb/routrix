<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import ModelsPage from '../../../features/models/ui/ModelsPage.svelte';
</script>

<svelte:head>
  <title>Combos &amp; Model Alias | Routrix</title>
</svelte:head>

<DashboardShell
  title="Combos &amp; Model Alias"
  subtitle="Model combos with fallback/round-robin routing and deterministic model aliases."
>
  <ModelsPage />
</DashboardShell>
