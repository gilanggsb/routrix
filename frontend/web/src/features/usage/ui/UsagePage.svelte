<script lang="ts">
  import { onMount } from 'svelte';
  import type {
    RequestDetailItem,
    UsageHistoryItem,
    UsageStatsResponse
  } from '../../../lib/api-client';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { fetchUsageAll } from '../services/usage-api';
  import UsageStatsCards from './UsageStatsCards.svelte';
  import UsageHistoryTable from './UsageHistoryTable.svelte';
  import RequestDetailsPanel from './RequestDetailsPanel.svelte';
  import './UsagePage.css';

  let stats: UsageStatsResponse | null = $state(null);
  let history: UsageHistoryItem[] = $state([]);
  let details: RequestDetailItem[] = $state([]);
  let loading = $state(true);
  let errorMsg = $state('');

  async function loadUsage() {
    loading = true;
    errorMsg = '';
    const res = await fetchUsageAll();
    loading = false;
    stats = res.stats;
    history = res.history;
    details = res.details;
    if (res.error) errorMsg = res.error;
  }

  onMount(() => {
    void loadUsage();
  });
</script>

<div class="usage-page">
  <StatusBanner {errorMsg} />
  <UsageStatsCards {stats} {loading} />
  <UsageHistoryTable {history} {loading} onrefresh={() => void loadUsage()} />
  <RequestDetailsPanel {details} {loading} />
</div>
