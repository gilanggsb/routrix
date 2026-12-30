<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { onMount } from 'svelte';
  import type { UsageBreakdownItem, UsageBreakdownResponse } from '../../../lib/api-client';
  import { formatUserDateTime } from '../../../lib/datetime';
  import {
    groupModelBreakdownRows,
    toAllocatedRow,
    type AllocatedBreakdownRow,
    type GroupedBreakdownRow
  } from '../logic/breakdown';
  import { formatEstimatedUsd, formatMetricAxisValue } from '../logic/daily-usage';
  import { formatRelativeAge } from '../logic/topology';

  let {
    breakdown,
    loading,
    error,
    onretry,
    initialDimension
  }: {
    initialDimension?: 'models' | 'providers' | 'accounts' | 'apiKeys';
    breakdown: UsageBreakdownResponse | null;
    loading: boolean;
    error: string | null;
    onretry?: () => void;
  } = $props();

  type ChartMetric = 'tokens' | 'requests';
  type BreakdownDim = 'models' | 'providers' | 'accounts' | 'apiKeys';
  type TableMode = 'costs' | 'tokens';

  const PROVIDER_PALETTE = ['var(--rx-model-0)', 'var(--rx-model-1)', 'var(--rx-model-4)', 'var(--rx-model-3)', 'var(--rx-model-2)', 'var(--rx-model-5)'];
  const MODEL_PALETTE = ['var(--rx-model-4)', 'var(--rx-model-0)', 'var(--rx-model-3)', 'var(--rx-model-1)', 'var(--rx-model-2)', 'var(--rx-model-5)'];

  let providerMetric = $state<ChartMetric>('tokens');
  let modelMetric = $state<ChartMetric>('tokens');
  let dimension = $state<BreakdownDim>('models');
  let lastInitialDimension = $state<BreakdownDim | undefined>(undefined);

  $effect(() => {
    if (initialDimension && initialDimension !== lastInitialDimension) {
      dimension = initialDimension;
      lastInitialDimension = initialDimension;
    }
  });
  let tableMode = $state<TableMode>('costs');
  let expandedGroups = $state<Record<string, boolean>>({});
  let nowMs = $state(Date.now());

  onMount(() => {
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 30_000);
    return () => clearInterval(timer);
  });

  function metricVal(item: UsageBreakdownItem, metric: ChartMetric): number {
    return metric === 'tokens' ? item.totalTokens : item.requests;
  }

  let providerBars = $derived.by(() => {
    const items = (breakdown?.providers.items ?? []).slice(0, 6);
    const max = Math.max(0, ...items.map((item) => metricVal(item, providerMetric)));
    const scaleMax = max > 0 ? max * 1.08 : 1;
    return {
      max: scaleMax,
      ticks: [1, 0.75, 0.5, 0.25, 0].map((ratio) =>
        formatMetricAxisValue(scaleMax * ratio, providerMetric)
      ),
      items: items.map((item, idx) => {
        const val = metricVal(item, providerMetric);
        const pct = max > 0 ? Math.max(4, (val / scaleMax) * 100) : 0;
        return {
          key: `${item.id ?? item.label}-${idx}`,
          label: item.label || 'Unknown',
          value: val,
          pct,
          color: PROVIDER_PALETTE[idx % PROVIDER_PALETTE.length]
        };
      })
    };
  });

  let modelBars = $derived.by(() => {
    const items = (breakdown?.models.items ?? []).slice(0, 5);
    const max = Math.max(0, ...items.map((item) => metricVal(item, modelMetric)));
    const scaleMax = max > 0 ? max * 1.08 : 1;
    return {
      max: scaleMax,
      ticks: [0, 0.25, 0.5, 0.75, 1].map((ratio) =>
        formatMetricAxisValue(scaleMax * ratio, modelMetric)
      ),
      items: items.map((item, idx) => {
        const val = metricVal(item, modelMetric);
        const pct = max > 0 ? Math.max(4, (val / scaleMax) * 100) : 0;
        return {
          key: `${item.label}-${idx}`,
          label: item.label || 'Unknown',
          value: val,
          pct,
          color: MODEL_PALETTE[idx % MODEL_PALETTE.length]
        };
      })
    };
  });

  let modelLabelCh = $derived(
    Math.min(18, Math.max(6, ...modelBars.items.map((bar) => bar.label.length)))
  );

  const DIMENSION_LABELS: Record<BreakdownDim, { title: string; colLabel: string; secondCol: string; emptyText: string }> = {
    models: { title: 'Usage by Model', colLabel: 'MODEL', secondCol: 'PROVIDER', emptyText: 'No model usage recorded.' },
    providers: { title: 'Usage by Provider', colLabel: 'PROVIDER', secondCol: 'SOURCE', emptyText: 'No provider usage recorded.' },
    accounts: { title: 'Usage by Account', colLabel: 'ACCOUNT', secondCol: 'SOURCE', emptyText: 'No account usage recorded.' },
    apiKeys: { title: 'Usage by API Key', colLabel: 'API KEY', secondCol: 'SOURCE', emptyText: 'No API key usage recorded.' }
  };

  let groupedModels = $derived<GroupedBreakdownRow[]>(
    dimension === 'models' ? groupModelBreakdownRows(breakdown) : []
  );

  let flatRows = $derived.by<AllocatedBreakdownRow[]>(() => {
    if (!breakdown || dimension === 'models') return [];
    const slice = breakdown[dimension];
    return slice.items.map((item, idx) =>
      toAllocatedRow(item, `${dimension}-${item.id ?? item.label}-${idx}`, item.missing ? 'Removed' : 'Active')
    );
  });

  function isGroupTruncated(): boolean {
    if (!breakdown) return false;
    return breakdown[dimension].truncated;
  }

  function toggleGroup(groupKey: string) {
    expandedGroups = {
      ...expandedGroups,
      [groupKey]: !expandedGroups[groupKey]
    };
  }

  function formatLastUsed(ts: string | null): string {
    return ts ? formatRelativeAge(ts, nowMs) : '—';
  }

  function formatCostCell(cost: number): string {
    return cost > 0 ? formatEstimatedUsd(cost) : '—';
  }

  function summaryViaBadge(group: GroupedBreakdownRow): string | null {
    const aliases = Array.from(
      new Set(
        group.children
          .map((child) => child.requestedModel)
          .filter((name): name is string => Boolean(name))
      )
    );
    if (aliases.length === 0) return null;
    if (aliases.length === 1) return `via ${aliases[0]}`;
    return `via ${aliases[0]} +${aliases.length - 1}`;
  }
</script>

<section class="usage-breakdown-section" aria-labelledby="breakdown-heading">
  <div class="usage-section-heading compact">
    <h2 id="breakdown-heading">Top Usage Breakdown</h2>
  </div>

  {#if error}
    <p class="rx-muted">Usage breakdown is unavailable.</p>
  {:else if loading && !breakdown}
    <p class="rx-muted">Loading usage breakdown…</p>
  {:else}
    <div class="usage-breakdown-charts">
      <section class="rx-card breakdown-chart-card" aria-labelledby="by-provider-heading">
        <div class="breakdown-chart-header">
          <div class="breakdown-title-group">
            <h3 id="by-provider-heading">By Provider</h3>
            {#if breakdown?.providers.truncated}
              <span class="breakdown-top-badge">Top {breakdown.limit}</span>
            {/if}
          </div>
          <div class="usage-segmented small" role="group" aria-label="By Provider metric">
            <Button
              unstyled
              type="button"
              class={`usage-seg-btn${providerMetric === 'tokens' ? ' active' : ''}`}
              aria-pressed={providerMetric === 'tokens'}
              onclick={() => (providerMetric = 'tokens')}
            >Tokens</Button>
            <Button
              unstyled
              type="button"
              class={`usage-seg-btn${providerMetric === 'requests' ? ' active' : ''}`}
              aria-pressed={providerMetric === 'requests'}
              onclick={() => (providerMetric = 'requests')}
            >Requests</Button>
          </div>
        </div>
        {#if providerBars.items.length === 0}
          <p class="rx-muted">No provider usage recorded.</p>
        {:else}
          <div class="provider-chart-frame">
            <div class="provider-y-axis" aria-hidden="true">
              {#each providerBars.ticks as tick}
                <span>{tick}</span>
              {/each}
            </div>
            <div class="provider-plot-area">
              <div class="provider-gridlines" aria-hidden="true">
                {#each providerBars.ticks as _}
                  <div class="provider-gridline"></div>
                {/each}
              </div>
              <div class="provider-bars">
                {#each providerBars.items as bar (bar.key)}
                  <div class="provider-bar-col">
                    <div class="provider-bar-track" title={`${bar.label}: ${bar.value.toLocaleString('en-US')}`}>
                      <div
                        class="provider-bar-fill"
                        style:height="{bar.pct}%"
                        style:background={bar.color}
                      ></div>
                    </div>
                    <span class="provider-bar-label" title={bar.label}>{bar.label}</span>
                  </div>
                {/each}
              </div>
            </div>
          </div>
        {/if}
      </section>

      <section class="rx-card breakdown-chart-card" aria-labelledby="top-models-heading">
        <div class="breakdown-chart-header">
          <div class="breakdown-title-group">
            <h3 id="top-models-heading">Top Models</h3>
            {#if breakdown?.models.truncated}
              <span class="breakdown-top-badge">Top {breakdown.limit}</span>
            {/if}
          </div>
          <div class="usage-segmented small" role="group" aria-label="Top Models metric">
            <Button
              unstyled
              type="button"
              class={`usage-seg-btn${modelMetric === 'tokens' ? ' active' : ''}`}
              aria-pressed={modelMetric === 'tokens'}
              onclick={() => (modelMetric = 'tokens')}
            >Tokens</Button>
            <Button
              unstyled
              type="button"
              class={`usage-seg-btn${modelMetric === 'requests' ? ' active' : ''}`}
              aria-pressed={modelMetric === 'requests'}
              onclick={() => (modelMetric = 'requests')}
            >Requests</Button>
          </div>
        </div>
        {#if modelBars.items.length === 0}
          <p class="rx-muted">No model usage recorded.</p>
        {:else}
          <div class="model-bars-frame" style:--model-label-w="{modelLabelCh + 1}ch">
            <div class="model-bars">
              {#each modelBars.items as bar (bar.key)}
                <div class="model-bar-row" title={`${bar.label}: ${bar.value.toLocaleString('en-US')}`}>
                  <span class="model-bar-label rx-mono">{bar.label}</span>
                  <div class="model-bar-track">
                    <div
                      class="model-bar-fill"
                      style:width="{bar.pct}%"
                      style:background={bar.color}
                    ></div>
                  </div>
                </div>
              {/each}
            </div>
            <div class="model-x-axis" aria-hidden="true">
              <div class="model-x-axis-spacer"></div>
              <div class="model-x-ticks">
                {#each modelBars.ticks as tick}
                  <span>{tick}</span>
                {/each}
              </div>
            </div>
          </div>
        {/if}
      </section>
    </div>

    <div class="breakdown-table-section">
      <div class="breakdown-table-toolbar">
        <select class="breakdown-dim-select" bind:value={dimension} aria-label="Breakdown dimension">
          <option value="models">Usage by Model</option>
          <option value="providers">Usage by Provider</option>
          <option value="accounts">Usage by Account</option>
          <option value="apiKeys">Usage by API Key</option>
        </select>

        <div class="breakdown-toolbar-right">
          {#if isGroupTruncated()}
            <span class="rx-muted">Showing top {breakdown?.limit}</span>
          {/if}
          <div class="usage-segmented small" role="tablist" aria-label="Breakdown table mode">
            <Button
              unstyled
              type="button"
              role="tab"
              class={`usage-seg-btn${tableMode === 'costs' ? ' active' : ''}`}
              aria-selected={tableMode === 'costs'}
              onclick={() => (tableMode = 'costs')}
            >Costs</Button>
            <Button
              unstyled
              type="button"
              role="tab"
              class={`usage-seg-btn${tableMode === 'tokens' ? ' active' : ''}`}
              aria-selected={tableMode === 'tokens'}
              onclick={() => (tableMode = 'tokens')}
            >Tokens</Button>
          </div>
        </div>
      </div>

      {#if (dimension === 'models' && groupedModels.length === 0) || (dimension !== 'models' && flatRows.length === 0)}
        <div class="rx-card breakdown-table-card breakdown-empty-card">
          <p class="rx-muted">{DIMENSION_LABELS[dimension].emptyText}</p>
        </div>
      {:else}
        <div class="rx-card breakdown-table-card">
          <div class="rx-table-wrap">
            <table class="breakdown-full-table">
            <thead>
              <tr>
                <th>{DIMENSION_LABELS[dimension].colLabel}</th>
                <th>{DIMENSION_LABELS[dimension].secondCol}</th>
                <th class="num">REQUESTS</th>
                <th class="num">LAST USED</th>
                {#if tableMode === 'costs'}
                  <th class="num">INPUT COST</th>
                  <th class="num">CACHED COST</th>
                  <th class="num">OUTPUT COST</th>
                  <th class="num">TOTAL COST</th>
                {:else}
                  <th class="num">INPUT TOKENS</th>
                  <th class="num">CACHED</th>
                  <th class="num">OUTPUT TOKENS</th>
                  <th class="num">TOTAL TOKENS</th>
                {/if}
              </tr>
            </thead>
            <tbody>
              {#if dimension === 'models'}
                {#each groupedModels as group (group.groupKey)}
                  {@const expanded = Boolean(expandedGroups[group.groupKey])}
                  {@const viaText = summaryViaBadge(group)}
                  <tr class="breakdown-row-group" class:expanded>
                    <th scope="row" class="breakdown-cell-primary">
                      <div class="breakdown-model-cell">
                        {#if group.children.length > 0}
                          <Button
                            unstyled
                            type="button"
                            class="breakdown-expand-btn"
                            aria-expanded={expanded}
                            aria-label={`Toggle ${group.summary.label} breakdown`}
                            onclick={() => toggleGroup(group.groupKey)}
                          >
                            <span class="breakdown-chevron" aria-hidden="true">{expanded ? '▾' : '▸'}</span>
                            <span class="rx-mono breakdown-model-name" title={group.summary.label}>{group.summary.label}</span>
                          </Button>
                        {:else}
                          <span class="rx-mono breakdown-model-name" title={group.summary.label}>{group.summary.label}</span>
                        {/if}
                        {#if viaText}
                          <span class="via-badge" title={`Triggered ${viaText}`}>{viaText}</span>
                        {/if}
                      </div>
                    </th>
                    <td class="breakdown-cell-provider">
                      <span class="rx-muted">—</span>
                    </td>
                    <td class="num">{group.summary.requests.toLocaleString('en-US')}</td>
                    <td class="num rx-muted" title={group.summary.lastUsed ? formatUserDateTime(group.summary.lastUsed) : undefined}>
                      {formatLastUsed(group.summary.lastUsed)}
                    </td>
                    {#if tableMode === 'costs'}
                      <td class="num">{formatCostCell(group.summary.inputCost)}</td>
                      <td class="num">{formatCostCell(group.summary.cachedCost)}</td>
                      <td class="num">{formatCostCell(group.summary.outputCost)}</td>
                      <td class="num cost-accent">{formatEstimatedUsd(group.summary.totalCost)}</td>
                    {:else}
                      <td class="num">{group.summary.promptTokens.toLocaleString('en-US')}</td>
                      <td class="num">{group.summary.cachedTokens.toLocaleString('en-US')}</td>
                      <td class="num">{group.summary.completionTokens.toLocaleString('en-US')}</td>
                      <td class="num">{group.summary.totalTokens.toLocaleString('en-US')}</td>
                    {/if}
                  </tr>

                  {#if expanded}
                    {#each group.children as child (child.key)}
                      <tr class="breakdown-row-child">
                        <th scope="row" class="breakdown-cell-primary">
                          <div class="breakdown-child-cell">
                            <span class="rx-mono breakdown-model-name" title={child.label}>{child.label}</span>
                            {#if child.requestedModel}
                              <span class="via-badge">via {child.requestedModel}</span>
                            {/if}
                          </div>
                        </th>
                        <td class="breakdown-cell-provider">
                          <span class="provider-pill">{child.providerLabel}</span>
                        </td>
                        <td class="num">{child.requests.toLocaleString('en-US')}</td>
                        <td class="num rx-muted" title={child.lastUsed ? formatUserDateTime(child.lastUsed) : undefined}>
                          {formatLastUsed(child.lastUsed)}
                        </td>
                        {#if tableMode === 'costs'}
                          <td class="num">{formatCostCell(child.inputCost)}</td>
                          <td class="num">{formatCostCell(child.cachedCost)}</td>
                          <td class="num">{formatCostCell(child.outputCost)}</td>
                          <td class="num cost-accent">{formatEstimatedUsd(child.totalCost)}</td>
                        {:else}
                          <td class="num">{child.promptTokens.toLocaleString('en-US')}</td>
                          <td class="num">{child.cachedTokens.toLocaleString('en-US')}</td>
                          <td class="num">{child.completionTokens.toLocaleString('en-US')}</td>
                          <td class="num">{child.totalTokens.toLocaleString('en-US')}</td>
                        {/if}
                      </tr>
                    {/each}
                  {/if}
                {/each}
              {:else}
                {#each flatRows as row (row.key)}
                  <tr>
                    <th scope="row" class="breakdown-cell-primary">
                      <span class="rx-mono breakdown-model-name" title={row.label}>{row.label}</span>
                    </th>
                    <td class="breakdown-cell-provider">
                      <span class="provider-pill">{row.providerLabel}</span>
                    </td>
                    <td class="num">{row.requests.toLocaleString('en-US')}</td>
                    <td class="num rx-muted" title={row.lastUsed ? formatUserDateTime(row.lastUsed) : undefined}>
                      {formatLastUsed(row.lastUsed)}
                    </td>
                    {#if tableMode === 'costs'}
                      <td class="num">{formatCostCell(row.inputCost)}</td>
                      <td class="num">{formatCostCell(row.cachedCost)}</td>
                      <td class="num">{formatCostCell(row.outputCost)}</td>
                      <td class="num cost-accent">{formatEstimatedUsd(row.totalCost)}</td>
                    {:else}
                      <td class="num">{row.promptTokens.toLocaleString('en-US')}</td>
                      <td class="num">{row.cachedTokens.toLocaleString('en-US')}</td>
                      <td class="num">{row.completionTokens.toLocaleString('en-US')}</td>
                      <td class="num">{row.totalTokens.toLocaleString('en-US')}</td>
                    {/if}
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
          </div>
        </div>
      {/if}
    </div>
  {/if}
</section>
