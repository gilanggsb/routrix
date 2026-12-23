<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import PrivacyFirewallCard from '../../settings/ui/PrivacyFirewallCard.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { SettingsState } from '../../settings/state/settings-state.svelte';
  import '../../settings/ui/SettingsPage.css';
  import { fetchPrivacyFindings } from '../../settings/services/privacy-findings-api';
  import {
    parsePrivacyTabHash,
    privacyTabHash,
    type PrivacyTabId
  } from '../logic/tabs';

  const settings = new SettingsState();
  let tab = $state<PrivacyTabId>('policy');
  // 7-day counts per rule. Stays null when the fetch fails, so the tab shows a dash.
  let ruleCounts = $state<Record<string, number> | null>(null);

  async function loadRuleCounts(): Promise<void> {
    try {
      const result = await fetchPrivacyFindings(7);
      ruleCounts = result.ok ? (result.data.ruleCounts ?? null) : null;
    } catch {
      ruleCounts = null;
    }
  }

  function selectTab(id: PrivacyTabId): void {
    tab = id;
    if (window.location.hash !== privacyTabHash(id)) {
      void goto(privacyTabHash(id), { replace: true, reset: false });
    }
  }

  onMount(() => {
    tab = parsePrivacyTabHash(window.location.hash);
    const onHashChange = () => {
      tab = parsePrivacyTabHash(window.location.hash);
    };
    window.addEventListener('hashchange', onHashChange);
    void settings.loadSettings();
    void loadRuleCounts();
    return () => window.removeEventListener('hashchange', onHashChange);
  });
</script>

<div class="settings-page">
  <StatusBanner errorMsg={settings.ui.errorMsg} notice={settings.ui.notice} />
  <PrivacyFirewallCard
    initialValues={settings.privacyFirewall}
    loading={settings.loading}
    busy={settings.ui.busy}
    errorMsg={settings.privacyError}
    {tab}
    {ruleCounts}
    ontabchange={selectTab}
    onsave={settings.savePrivacyFirewall}
  />
</div>
