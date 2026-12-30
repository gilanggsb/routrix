<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import PrivacyFirewallCard from '../../settings/ui/PrivacyFirewallCard.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import SuccessToast from '../../dashboard/ui/SuccessToast.svelte';
  import { isPending } from '../../dashboard/logic/action-runner';
  import { isPrivacyWritePending } from '../../settings/logic/privacy-write-lock';
  import { SettingsState } from '../../settings/state/settings-state.svelte';
  import '../../settings/ui/SettingsPage.css';
  import type { PrivacyFindings } from '../../settings/services/privacy-findings-api';
  import type { FindingsDays } from '../logic/findings';
  import { tryIt } from '../state/try-it-state.svelte';
  import {
    createChatPrivacyAccessModel,
    loadChatPrivacyAccessSetting,
    saveChatPrivacyAccessSetting
  } from '../logic/chat-privacy-access';
  import ChatPrivacyAccessCard from './ChatPrivacyAccessCard.svelte';
  import {
    isPrivacyTryHash,
    parsePrivacyTabHash,
    privacyTabHash,
    type PrivacyTabId
  } from '../logic/tabs';

  const settings = new SettingsState();
  // Loaded on every open, so a value changed elsewhere shows.
  let chatAccess = $state(createChatPrivacyAccessModel());
  let tab = $state<PrivacyTabId>('policy');
  // 7-day counts per rule. Stays null when the fetch fails, so the tab shows a dash.
  let ruleCounts = $state<Record<string, number> | null>(null);

  // The Findings tab loads the data. Its 7-day result also gives the rule counts.
  function onFindings(days: FindingsDays, data: PrivacyFindings | null): void {
    if (days === 7) ruleCounts = data?.ruleCounts ?? null;
  }

  function selectTab(id: PrivacyTabId): void {
    tab = id;
    if (window.location.hash !== privacyTabHash(id)) {
      void goto(privacyTabHash(id), { replace: true, reset: false });
    }
  }

  // Closing a drawer that "#test" opened moves the hash to Policy.
  function closeTry(): void {
    tryIt.open = false;
    if (isPrivacyTryHash(window.location.hash)) {
      void goto(privacyTabHash('policy'), { replace: true, reset: false });
    }
  }

  function readHash(): void {
    tab = parsePrivacyTabHash(window.location.hash);
    // Only open here. The header button can be clicked before this page mounts,
    // so closing here would undo that click.
    if (isPrivacyTryHash(window.location.hash)) tryIt.open = true;
  }

  onMount(() => {
    readHash();
    const onHashChange = readHash;
    window.addEventListener('hashchange', onHashChange);
    void settings.loadSettings();
    void loadChatPrivacyAccessSetting(chatAccess);
    return () => {
      window.removeEventListener('hashchange', onHashChange);
      tryIt.open = false;
    };
  });
</script>

<div class="settings-page">
  <StatusBanner errorMsg={settings.ui.errorMsg} />
  <SuccessToast message={settings.ui.notice} ondismiss={() => (settings.ui.notice = '')} />
  <ChatPrivacyAccessCard
    enabled={chatAccess.enabled}
    loading={chatAccess.loading}
    busy={chatAccess.ui.pending.length > 0}
    loadError={chatAccess.loadError}
    errorMsg={chatAccess.ui.errorMsg}
    notice={chatAccess.ui.notice}
    onsave={(enabled) => saveChatPrivacyAccessSetting(chatAccess, enabled)}
  />
  <PrivacyFirewallCard
    initialValues={settings.privacyFirewall}
    loading={settings.loading}
    busy={isPrivacyWritePending(settings.ui)}
    saving={isPending(settings.ui, 'save:privacy')}
    errorMsg={settings.privacyError}
    {tab}
    {ruleCounts}
    tryOpen={tryIt.open}
    onclosetry={closeTry}
    ontabchange={selectTab}
    onfindings={onFindings}
    onsave={settings.savePrivacyFirewall}
  />
</div>
