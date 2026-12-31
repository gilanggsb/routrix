<script lang="ts">
  import { Cpu, Globe, Play, RefreshCw, Server, X } from '@lucide/svelte';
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

  let providerOptions = $derived<SearchableSelectOption[]>(
    probe.providers.map((p) => ({
      value: p.id,
      label: p.name,
      meta: `${p.prefix} (${p.models.length} models)`
    }))
  );

  let providerModelOptions = $derived<SearchableSelectOption[]>(
    (probe.selectedProvider?.models ?? []).map((m) => ({
      value: m,
      label: m
    }))
  );

  let gatewayModelOptions = $derived<SearchableSelectOption[]>(
    probe.gatewayModels.map((m) => ({
      value: m,
      label: m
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
    <span class="probe-mode-head"><Server size={17} /> Provider</span>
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
    <span class="probe-mode-head"><Cpu size={17} /> Model / Combo</span>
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
    <span class="probe-mode-head"><Globe size={17} /> Custom endpoint</span>
    <p class="probe-mode-desc">
      Call a public OpenAI/Anthropic base URL directly with a memory-only API key.
    </p>
  </Button>
</div>

<section class="rx-card probe-config-card" aria-label="Probe configuration">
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
    <div class="probe-form-grid">
      <div class="rx-field">
        <label for="probe-provider-select">Provider</label>
        <SearchableSelect
          id="probe-provider-select"
          bind:value={
            () => probe.selectedProviderId,
            (id) => probe.selectProvider(id)
          }
          options={providerOptions}
          placeholder="Select provider…"
          searchPlaceholder="Search providers…"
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
          emptyMessage="No models configured for this provider."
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
          searchPlaceholder="Search models…"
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
    <div class="rx-field probe-claim-override">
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
      Sends 3–9 requests (up to 3 rounds × 3 challenges). Provider &amp; Model modes use a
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

{#if probe.activeRun}
  {@const run = probe.activeRun}
  <section class="rx-card probe-result-card" aria-label="Probe result" data-testid="probe-result-card">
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
      <div class="probe-samples-list" role="status" aria-live="polite">
        {#each run.samples as sample (sample.index)}
          <div class="probe-sample-box">
            <div class="probe-sample-top">
              <span>Sample {sample.index + 1}</span>
              <span class="rx-badge">{sample.state}</span>
            </div>
            <div class="rx-muted">
              {sample.parsedCount} / {sample.expectedCount} numbers
            </div>
            {#if sample.error}
              <div class="rx-muted" style="color: var(--rx-danger);">{sample.error}</div>
            {/if}
          </div>
        {/each}
        {#if run.samples.length === 0}
          <div class="rx-muted">Preparing reference data and challenges…</div>
        {/if}
      </div>
    {:else if run.verdict}
      {@const v = run.verdict}
      <div class={`probe-verdict-banner tone-${verdictTone(v.level)}`}>
        <div>
          <strong>{verdictLabel(v.level)}</strong>
          <p class="rx-muted" style="margin: 0.2rem 0 0;">{v.reason}</p>
        </div>
        <span class="rx-badge">{run.status}</span>
      </div>

      <div class="probe-metrics-grid">
        <div class="probe-metric-cell">
          <span class="probe-metric-label">Claimed</span>
          <span class="probe-metric-val">{run.claim || '—'}</span>
        </div>
        <div class="probe-metric-cell">
          <span class="probe-metric-label">Detected</span>
          <span class="probe-metric-val">{v.detectedName ?? v.detectedModel ?? '—'}</span>
        </div>
        <div class="probe-metric-cell">
          <span class="probe-metric-label">Confidence</span>
          <span class="probe-metric-val">{formatConfidence(v.confidence)}</span>
        </div>
        <div class="probe-metric-cell">
          <span class="probe-metric-label">Rounds &amp; valid</span>
          <span class="probe-metric-val">
            {run.rounds.length} ({validSamplesTotal}/{totalSamplesTotal})
          </span>
        </div>
      </div>

      <details class="probe-details">
        <summary>Per-round top-3 breakdown</summary>
        <div class="probe-details-body">
          {#each run.rounds as round (round.round)}
            <div>
              <strong>Round {round.round}</strong> ({round.validSamples}/{round.totalSamples} valid)
              {#if round.error}
                <span class="rx-muted"> — {round.error}</span>
              {/if}
              {#if round.analysis?.results?.length}
                <ul>
                  {#each round.analysis.results.slice(0, 3) as cand}
                    <li>
                      <code>{cand.model}</code> ({cand.familyName}) — {formatConfidence(cand.probability)}
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>
          {/each}
        </div>
      </details>

      <details class="probe-details">
        <summary>Accuracy basis &amp; limitations</summary>
        <div class="probe-details-body">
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
  </section>
{/if}
