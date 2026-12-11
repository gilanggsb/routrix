<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import ModelsPage from '../../../features/models/ui/ModelsPage.svelte';
</script>

<svelte:head>
  <title>Combos | Routrix</title>
</svelte:head>

<DashboardShell
  title="Combos"
  subtitle="Model combos with fallback and round-robin routing."
>
  <ModelsPage />
</DashboardShell>
