<script lang="ts">
  import { onMount } from 'svelte';
  import type {
    RequestDetailItem,
    UsageHistoryItem,
    UsageStatsResponse
  } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { loadUsageData, resetPricingAction, savePricingAction } from '../logic/usage';
  import type { PricingSnapshot } from '../services/usage-api';
  import UsageStatsCards from './UsageStatsCards.svelte';
  import PricingRatesCard from './PricingRatesCard.svelte';
  import UsageHistoryTable from './UsageHistoryTable.svelte';
  import RequestDetailsPanel from './RequestDetailsPanel.svelte';
  import './UsagePage.css';

  let stats: UsageStatsResponse | null = $state(null);
  let history: UsageHistoryItem[] = $state([]);
  let details: RequestDetailItem[] = $state([]);
  let pricing: PricingSnapshot = $state({ rates: {}, overrides: {} });
  let loading = $state(true);
  let ui = $state(createActionState());

  async function refresh() {
    loading = true;
    const res = await loadUsageData();
    loading = false;
    stats = res.stats;
    history = res.history;
    details = res.details;
    pricing = res.pricing;
    if (res.error) ui.errorMsg = res.error;
  }

  onMount(() => {
    void refresh();
  });

  async function handleSaveRate(model: string, rate: { input: number; output: number }) {
    const res = await savePricingAction(ui, model, rate, refresh);
    return res.ok;
  }

  async function handleResetRate(model: string) {
    await resetPricingAction(ui, model, refresh);
  }
</script>

<div class="usage-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  <UsageStatsCards {stats} {loading} />
  <PricingRatesCard
    {pricing}
    {loading}
    busy={ui.busy}
    onsaveRate={handleSaveRate}
    onresetRate={handleResetRate}
  />
  <UsageHistoryTable {history} {loading} onrefresh={() => void refresh()} />
  <RequestDetailsPanel {details} {loading} />
</div>
