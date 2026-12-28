<script lang="ts">
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import DashboardChatPanel from '../../../features/dashboard/ui/DashboardChatPanel.svelte';
</script>

<svelte:head>
  <title>Local Chat | Routrix</title>
  <meta name="description" content="Authenticated local dashboard chat playground." />
</svelte:head>

<DashboardShell
  title="Local Chat"
  subtitle="Chat directly with your configured providers, combos, and model aliases."
>
  {#snippet children(sessionState)}
    <DashboardChatPanel initialSessionState={sessionState} />
  {/snippet}
</DashboardShell>
