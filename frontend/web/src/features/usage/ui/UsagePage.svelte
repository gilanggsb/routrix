<script lang="ts">
  import { onMount } from 'svelte';
  import type {
    RequestDetailItem,
    UsageHistoryItem,
    UsageStatsResponse
  } from '../../../lib/api-client';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { loadUsageData } from '../logic/usage';
  import UsageStatsCards from './UsageStatsCards.svelte';
  import UsageHistoryTable from './UsageHistoryTable.svelte';
  import RequestDetailsPanel from './RequestDetailsPanel.svelte';
  import './UsagePage.css';

  let stats: UsageStatsResponse | null = $state(null);
  let history: UsageHistoryItem[] = $state([]);
  let details: RequestDetailItem[] = $state([]);
  let loading = $state(true);
  let errorMsg = $state('');

  async function refresh() {
    loading = true;
    errorMsg = '';
    const res = await loadUsageData();
    loading = false;
    stats = res.stats;
    history = res.history;
    details = res.details;
    if (res.error) errorMsg = res.error;
  }

  onMount(() => {
    void refresh();
  });
</script>

<div class="usage-page">
  <StatusBanner {errorMsg} />
  <UsageStatsCards {stats} {loading} />
  <UsageHistoryTable {history} {loading} onrefresh={() => void refresh()} />
  <RequestDetailsPanel {details} {loading} />
</div>
