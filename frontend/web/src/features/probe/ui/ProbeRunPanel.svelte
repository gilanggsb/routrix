<script lang="ts">
  import { ChevronDown, Cpu, Globe, Play, RefreshCw, Server, Sparkles, X } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import SearchableSelect, {
    type SearchableSelectOption
  } from '../../dashboard/components/SearchableSelect.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    formatConfidence,
    protocolLabel,
    verdictLabel,
    verdictTone,
    type ProbeProtocol
  } from '../logic/probe-pure';
  import type { ProbeState } from '../state/probe-state.svelte';

  interface Props {
    state: ProbeState;
    onopenhistory: () => void;
  }

  let { state: probe, onopenhistory }: Props = $props();

  const PROTOCOLS: Array<{ id: ProbeProtocol; title: string; hint: string }> = [
    { id: 'chat_completions', title: 'Chat Completions', hint: 'OpenAI /v1/chat/completions (Default)' },
    { id: 'responses', title: 'Responses', hint: 'OpenAI /v1/responses · Like Codex' },
    { id: 'messages', title: 'Messages', hint: 'Anthropic /v1/messages · Like Claude Code' }
  ];

  let providerGroupOptions = $derived<SearchableSelectOption[]>(
    probe.providerGroups.map((g) => ({
      value: g.id,
      label: g.name,
      meta: `${g.connections.length} connection${g.connections.length === 1 ? '' : 's'} · ${g.models.length} models`
    }))
  );

  let connectionOptions = $derived<SearchableSelectOption[]>(
    (probe.selectedProviderGroup?.connections ?? []).map((c) => ({
      value: c.id,
      label: c.name,
      meta: c.isActive ? c.prefix : `${c.prefix} (disabled)`
    }))
  );

  let providerModelOptions = $derived<SearchableSelectOption[]>(
    probe.availableProviderModels.map((m) => ({
      value: m,
      label: m
    }))
  );

  let gatewayModelOptions = $derived<SearchableSelectOption[]>(
    probe.modelCombos.map((m) => ({
      value: m.value,
      label: m.label,
      meta: m.meta
    }))
  );

  let customModelOptions = $derived<SearchableSelectOption[]>(
    probe.customModels.map((m) => ({
      value: m.id,
      label: m.id,
      meta: m.ownedBy ?? undefined
    }))
  );

  let libraryOptions = $derived<SearchableSelectOption[]>(
    probe.libraryModels.map((m) => ({
      value: m.id,
      label: m.displayName,
      meta: m.id
    }))
  );

  let isRunning = $derived(
    probe.activeRun !== null &&
      (probe.activeRun.status === 'preparing' || probe.activeRun.status === 'running')
  );

  let validSamplesTotal = $derived(
    probe.activeRun
      ? probe.activeRun.rounds.reduce((acc, r) => acc + r.validSamples, 0)
      : 0
  );
  let totalSamplesTotal = $derived(
    probe.activeRun
      ? probe.activeRun.rounds.reduce((acc, r) => acc + r.totalSamples, 0)
      : 0
  );
  let progressPct = $derived.by(() => {
    if (!probe.activeRun || probe.activeRun.samples.length === 0) return 8;
    const done = probe.activeRun.samples.filter(
      (s) => s.state === 'complete' || s.state === 'failed'
    ).length;
    return Math.max(12, Math.round((done / probe.activeRun.samples.length) * 100));
  });
</script>

<div class="probe-mode-grid" role="radiogroup" aria-label="Target mode">
  <Button
    unstyled
    type="button"
    role="radio"
    aria-checked={probe.mode === 'provider'}
    class={`probe-mode-card${probe.mode === 'provider' ? ' is-active' : ''}`}
    onclick={() => probe.setMode('provider')}
    data-testid="probe-mode-provider"
  >
    <span class="probe-mode-icon"><Server size={18} /></span>
    <span class="probe-mode-title">Provider</span>
    <p class="probe-mode-desc">
      Test one provider directly as <code>prefix/model</code> without combos or fallback.
    </p>
  </Button>

  <Button
    unstyled
    type="button"
    role="radio"
    aria-checked={probe.mode === 'model'}
    class={`probe-mode-card${probe.mode === 'model' ? ' is-active' : ''}`}
    onclick={() => probe.setMode('model')}
    data-testid="probe-mode-model"
  >
    <span class="probe-mode-icon"><Cpu size={18} /></span>
    <span class="probe-mode-title">Model / Combo</span>
    <p class="probe-mode-desc">
      Test a gateway model, alias, or combo through normal routing and fallback.
    </p>
  </Button>

  <Button
    unstyled
    type="button"
    role="radio"
    aria-checked={probe.mode === 'custom'}
    class={`probe-mode-card${probe.mode === 'custom' ? ' is-active' : ''}`}
    onclick={() => probe.setMode('custom')}
    data-testid="probe-mode-custom"
  >
    <span class="probe-mode-icon"><Globe size={18} /></span>
    <span class="probe-mode-title">Custom endpoint</span>
    <p class="probe-mode-desc">
      Call a public OpenAI/Anthropic base URL directly with a memory-only API key.
    </p>
  </Button>
</div>

<section class="rx-card probe-config-card" aria-label="Probe configuration">
  <div class="probe-card-head">
    <h2>
      <span class="probe-card-step">2</span>
      <span>Configure target &amp; protocol</span>
    </h2>
    <p>Pick the target model, API protocol, and expected identity before running the probe.</p>
  </div>

  {#if probe.conflictRunId}
    <div class="rx-banner error" role="alert">
      <span>Another probe run is currently in progress.</span>
      <Button
        variant="secondary"
        size="sm"
        onclick={() => void probe.watchRun(probe.conflictRunId)}
      >
        View progress
      </Button>
    </div>
  {:else if probe.errorMsg}
    <StatusBanner errorMsg={probe.errorMsg} />
  {/if}

  {#if probe.mode === 'provider'}
    <div class="probe-form-grid-3">
      <div class="rx-field">
        <label for="probe-provider-select">Provider</label>
        <SearchableSelect
          id="probe-provider-select"
          bind:value={
            () => probe.selectedProviderGroupId,
            (id) => probe.selectProviderGroup(id)
          }
          options={providerGroupOptions}
          placeholder="Select provider…"
          searchPlaceholder="Search providers…"
          emptyMessage="No providers configured."
        />
      </div>
      <div class="rx-field">
        <label for="probe-connection-select">Connection</label>
        <SearchableSelect
          id="probe-connection-select"
          bind:value={
            () => probe.selectedConnectionId,
            (id) => probe.selectConnection(id)
          }
          options={connectionOptions}
          placeholder="Select connection…"
          searchPlaceholder="Search connections…"
          emptyMessage="No connections for this provider."
        />
      </div>
      <div class="rx-field">
        <label for="probe-provider-model-select">Model</label>
        <SearchableSelect
          id="probe-provider-model-select"
          bind:value={probe.selectedProviderModel}
          options={providerModelOptions}
          placeholder="Select provider model…"
          searchPlaceholder="Search models…"
          emptyMessage="No models found for this provider."
        />
      </div>
    </div>
  {:else if probe.mode === 'model'}
    <div class="probe-form-grid single">
      <div class="rx-field">
        <label for="probe-gateway-model-select">Gateway model / alias / combo</label>
        <SearchableSelect
          id="probe-gateway-model-select"
          bind:value={probe.selectedGatewayModel}
          options={gatewayModelOptions}
          placeholder="Select model, alias, or combo…"
          searchPlaceholder="Search models, aliases, or combos…"
          emptyMessage="No gateway models, aliases, or combos found."
        />
      </div>
    </div>
  {:else}
    <div class="probe-custom-fetch-row">
      <div class="rx-field">
        <label for="probe-custom-url">Base URL</label>
        <input
          id="probe-custom-url"
          type="url"
          bind:value={probe.customBaseUrl}
          placeholder="https://api.example.com/v1"
        />
      </div>
      <div class="rx-field">
        <label for="probe-custom-key">API Key (memory-only)</label>
        <input
          id="probe-custom-key"
          type="password"
          autocomplete="off"
          bind:value={probe.customApiKey}
          placeholder="sk-..."
        />
      </div>
      <Button
        variant="secondary"
        icon={RefreshCw}
        loading={probe.fetchingCustomModels}
        loadingLabel="Fetching…"
        disabled={!probe.customBaseUrl.trim() || !probe.customApiKey.trim()}
        onclick={() => void probe.loadCustomModels()}
      >
        Fetch /models
      </Button>
    </div>

    {#if probe.customModelsError}
      <div class="rx-banner error" role="alert">
        <span>{probe.customModelsError}</span>
        <Button
          variant="secondary"
          size="sm"
          onclick={() => void probe.loadCustomModels()}
        >
          Retry
        </Button>
      </div>
    {/if}

    <div class="probe-form-grid single">
      <div class="rx-field">
        <label for="probe-custom-model-select">Model from /models</label>
        <SearchableSelect
          id="probe-custom-model-select"
          bind:value={probe.selectedCustomModel}
          options={customModelOptions}
          placeholder={probe.customModels.length ? 'Select model…' : 'Fetch /models first…'}
          searchPlaceholder="Search fetched models…"
          emptyMessage="Fetch /models to populate available models."
          disabled={probe.customModels.length === 0}
        />
      </div>
    </div>
  {/if}

  <div class="rx-field">
    <span class="probe-claim-label">Protocol</span>
    <div class="probe-protocol-strip" role="radiogroup" aria-label="Protocol">
      {#each PROTOCOLS as item}
        <Button
          unstyled
          type="button"
          role="radio"
          aria-checked={probe.protocol === item.id}
          class={`probe-protocol-option${probe.protocol === item.id ? ' is-active' : ''}`}
          onclick={() => (probe.protocol = item.id)}
          data-testid={`probe-protocol-${item.id}`}
        >
          <span class="probe-protocol-title">{item.title}</span>
          <span class="probe-protocol-hint">{item.hint}</span>
        </Button>
      {/each}
    </div>
  </div>

  <div class="probe-claim-row">
    <div class="probe-claim-info">
      <span class="probe-claim-label">Expected identity:</span>
      {#if probe.expectedIdentity}
        <code>{probe.expectedIdentity.id}</code>
        {#if probe.expectedIdentity.displayName && probe.expectedIdentity.displayName !== probe.expectedIdentity.id}
          <span class="rx-muted">({probe.expectedIdentity.displayName})</span>
        {/if}
      {:else if probe.activeTargetModel}
        <span class="rx-muted">Not auto-mapped — select from reference library or leave unmapped</span>
      {:else}
        <span class="rx-muted">Select a target model first</span>
      {/if}
    </div>
    <Button
      variant="secondary"
      size="sm"
      disabled={probe.libraryModels.length === 0}
      onclick={() => (probe.manualClaimOpen = !probe.manualClaimOpen)}
    >
      {probe.manualClaimOpen ? 'Done' : 'Change'}
    </Button>
  </div>

  {#if probe.manualClaimOpen}
    <div class="rx-field">
      <label for="probe-claim-select">Manual expected identity (Dubias reference library)</label>
      <SearchableSelect
        id="probe-claim-select"
        bind:value={probe.claimOverride}
        options={libraryOptions}
        placeholder="Search reference model ID…"
        searchPlaceholder="Search Dubias library…"
      />
    </div>
  {/if}

  <div class="probe-card-footer">
    <p class="probe-footer-note">
      Sends 3–9 requests (up to 3 rounds &times; 3 challenges). Provider &amp; Model modes use a
      temporary scoped key that is automatically deleted on finish; Custom mode keeps your API key
      in memory only and never writes it to DB, logs, or history.
    </p>
    <Button
      variant="primary"
      icon={Play}
      loading={probe.starting}
      loadingLabel="Starting…"
      disabled={!probe.canStart}
      onclick={() => void probe.startProbe()}
      data-testid="probe-start-btn"
    >
      Start Probe
    </Button>
  </div>
</section>

<section class="rx-card probe-result-card" aria-label="Probe result" data-testid="probe-result-card">
  {#if !probe.activeRun}
    <div class="probe-result-idle">
      <Sparkles size={22} style="color: var(--rx-accent);" />
      <strong>Ready to probe</strong>
      <p style="margin: 0;">
        Configure a target above and click <strong>Start Probe</strong> to inspect live sample
        progress and verdict calibration.
      </p>
    </div>
  {:else}
    {@const run = probe.activeRun}
    <div class="probe-card-footer" style="border-top: 0; padding-top: 0;">
      <div>
        <strong>{run.target}</strong>
        <span class="rx-muted"> · {protocolLabel(run.protocol)}</span>
        {#if run.currentRound > 0}
          <span class="rx-muted"> · Round {run.currentRound} of 3</span>
        {/if}
      </div>
      {#if isRunning}
        <Button
          variant="danger"
          size="sm"
          icon={X}
          loading={probe.cancelling}
          loadingLabel="Cancelling…"
          onclick={() => void probe.cancelActiveRun()}
        >
          Cancel
        </Button>
      {:else}
        <Button variant="secondary" size="sm" onclick={onopenhistory}>
          View History
        </Button>
      {/if}
    </div>

    {#if isRunning}
      <div class="probe-progress-track">
        <div class="probe-progress-fill" style={`width: ${progressPct}%;`}></div>
      </div>
      <div class="probe-samples-rows" role="status" aria-live="polite">
        {#each run.samples as sample (sample.index)}
          <div class="probe-sample-row">
            <div style="display: flex; align-items: center; gap: 0.55rem;">
              {#if sample.state === 'streaming' || sample.state === 'waiting'}
                <span class="probe-pulse-dot"></span>
              {/if}
              <strong>Sample {sample.index + 1}</strong>
              <span class="rx-badge">{sample.state}</span>
            </div>
            <div class="rx-muted">
              {sample.parsedCount} / {sample.expectedCount} numbers
              {#if sample.error}
                <span style="color: var(--rx-danger);"> · {sample.error}</span>
              {/if}
            </div>
          </div>
        {/each}
        {#if run.samples.length === 0}
          <div class="rx-muted">Preparing reference data and challenges…</div>
        {/if}
      </div>
    {:else if run.verdict}
      {@const v = run.verdict}
      <div class={`probe-verdict-strip tone-${verdictTone(v.level)}`}>
        <span class="rx-badge">{run.status}</span>
        <h3 class="probe-verdict-title">{verdictLabel(v.level)}</h3>
        <p class="rx-muted" style="margin: 0;">{v.reason}</p>
      </div>

      <div class="probe-metrics-grid">
        <div>
          <span class="probe-metric-label">Claimed</span>
          <span class="probe-metric-val">{run.claim || '—'}</span>
        </div>
        <div>
          <span class="probe-metric-label">Detected</span>
          <span class="probe-metric-val">{v.detectedName ?? v.detectedModel ?? '—'}</span>
        </div>
        <div>
          <span class="probe-metric-label">Confidence</span>
          <span class="probe-metric-val">{formatConfidence(v.confidence)}</span>
        </div>
        <div>
          <span class="probe-metric-label">Rounds &amp; valid</span>
          <span class="probe-metric-val">
            {run.rounds.length} ({validSamplesTotal}/{totalSamplesTotal})
          </span>
        </div>
      </div>

      <details class="probe-flat-details">
        <summary>
          <span>Per-round top-3 breakdown</span>
          <ChevronDown size={15} />
        </summary>
        <div class="probe-flat-details-body">
          <div class="probe-round-grid">
            {#each run.rounds as round (round.round)}
              <div class="probe-round-col">
                <div style="display: flex; justify-content: space-between; font-weight: 700; color: #fff;">
                  <span>Round {round.round}</span>
                  <span class="rx-muted">{round.validSamples}/{round.totalSamples} valid</span>
                </div>
                {#if round.error}
                  <p class="rx-muted" style="margin: 0;">{round.error}</p>
                {/if}
                {#if round.analysis?.results?.length}
                  {#each round.analysis.results.slice(0, 3) as cand}
                    <div class="probe-cand-row">
                      <code style="font-size: 0.8rem;">{cand.model}</code>
                      <span style="text-align: right; font-weight: 700;">
                        {formatConfidence(cand.probability)}
                      </span>
                      <div class="probe-cand-bar">
                        <div
                          class="probe-cand-fill"
                          style={`width: ${Math.round((cand.probability ?? 0) * 100)}%;`}
                        ></div>
                      </div>
                    </div>
                  {/each}
                {/if}
              </div>
            {/each}
          </div>
        </div>
      </details>

      <details class="probe-flat-details">
        <summary>
          <span>Accuracy basis &amp; limitations</span>
          <ChevronDown size={15} />
        </summary>
        <div class="probe-flat-details-body">
          <p style="margin: 0;">
            Thresholds are calibrated from the Dubias 2026-12-30 holdout evaluation (180 groups, 90
            model identities): single-round confidence &ge; 95% achieved 153/154 accuracy;
            two-round agreement &ge; 80% achieved 160/167 accuracy.
          </p>
          <p style="margin: 0;">
            Limitations: closed-set scoring applies only to models present in the Dubias reference
            library; results reflect only the requests sent during the probe; a provider that
            intentionally detects or spoofs probe prompts can still bypass detection.
          </p>
        </div>
      </details>
    {/if}
  {/if}
</section>
