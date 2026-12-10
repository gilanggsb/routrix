<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import KeysPage from '../../../features/keys/ui/KeysPage.svelte';
</script>

<svelte:head>
  <title>API Keys | Routrix</title>
</svelte:head>

<DashboardShell
  title="Client API Keys"
  subtitle="Metadata-only management for /v1/* client bearer keys. Raw keys are encrypted at rest and never echoed back."
>
  <KeysPage />
</DashboardShell>
