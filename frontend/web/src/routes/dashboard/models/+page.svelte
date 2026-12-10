<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import ModelsPage from '../../../features/models/ui/ModelsPage.svelte';
</script>

<svelte:head>
  <title>Models &amp; Combos | Routrix</title>
</svelte:head>

<DashboardShell
  title="Models, Aliases &amp; Combos"
  subtitle="Configure deterministic model aliases (T0.10 alias-to-model mapping) and ordered fallback combos."
>
  <ModelsPage />
</DashboardShell>
