<script lang="ts">
  import { AlertTriangle, ChevronDown, CircleX, Play, RefreshCw, X } from '@lucide/svelte';
  import { APP_ROUTES } from '../../../lib/routes';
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

  let noProviders = $derived(
    probe.mode === 'provider' && !probe.loading && probe.providerGroups.length === 0
  );

  let hasTargetSelected = $derived.by(() => {
    if (probe.mode === 'provider') {
      return Boolean(!noProviders && probe.selectedConnectionId && probe.selectedProviderModel);
    }
    if (probe.mode === 'model') {
      return Boolean(probe.selectedGatewayModel);
    }
    return Boolean(
      probe.customBaseUrl.trim() && probe.customApiKey.trim() && probe.selectedCustomModel
    );
  });

  let isUnknownModel = $derived(
    probe.libraryReady && hasTargetSelected && Boolean(probe.activeTargetModel) && !probe.expectedIdentity
  );

  let lastAutoUnknownKey = '';
  $effect(() => {
    const key = isUnknownModel ? `${probe.mode}:${probe.activeTargetModel}` : '';
    if (key && key !== lastAutoUnknownKey) {
      lastAutoUnknownKey = key;
      probe.manualClaimOpen = true;
    } else if (!key) {
      lastAutoUnknownKey = '';
    }
  });

  let step2Done = $derived(
    hasTargetSelected && (!probe.libraryReady || Boolean(probe.expectedIdentity))
  );

  let step3Done = $derived(probe.activeRun !== null && probe.activeRun.verdict !== null);

  let disabledReason = $derived.by(() => {
    if (probe.canStart) return '';
    if (isRunning) return 'A check is already running.';
    if (probe.starting) return 'Starting check…';
    if (probe.mode === 'provider') {
      if (probe.loading) return 'Loading providers…';
      if (probe.providerGroups.length === 0) return 'Connect a provider first.';
      return 'Pick a model first.';
    }
    if (probe.mode === 'model') {
      return 'Pick a model or combo first.';
    }
    if (!probe.customBaseUrl.trim() || !probe.customApiKey.trim()) {
      return 'Fill in Base URL and API key, then load models.';
    }
    return 'Load the models and pick one first.';
  });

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

<section class="rx-card probe-setup-card" aria-label="Set up the check" data-testid="probe-setup-card">
  {#if probe.conflictRunId}
    <div class="probe-setup-banner">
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
    </div>
  {:else if probe.errorMsg}
    <div class="probe-setup-banner">
      <StatusBanner errorMsg={probe.errorMsg} />
    </div>
  {/if}

  <ol class="probe-steps">
    <li>
      <span class="probe-step-num is-done" aria-hidden="true">1</span>
      <div class="probe-step-body">
        <header>
          <h2 id="probe-step-1">What do you want to check?</h2>
        </header>
        <fieldset class="probe-choices" aria-labelledby="probe-step-1">
          <label class="probe-choice" data-testid="probe-mode-provider">
            <strong>
              <input
                type="radio"
                name="probe-mode"
                value="provider"
                checked={probe.mode === 'provider'}
                onchange={() => probe.setMode('provider')}
              />
              One provider
            </strong>
            <span class="probe-muted">A single connected provider, no fallback.</span>
          </label>
          <label class="probe-choice" data-testid="probe-mode-model">
            <strong>
              <input
                type="radio"
                name="probe-mode"
                value="model"
                checked={probe.mode === 'model'}
                onchange={() => probe.setMode('model')}
              />
              Model or combo
            </strong>
            <span class="probe-muted">What your apps get through normal routing.</span>
          </label>
          <label class="probe-choice" data-testid="probe-mode-custom">
            <strong>
              <input
                type="radio"
                name="probe-mode"
                value="custom"
                checked={probe.mode === 'custom'}
                onchange={() => probe.setMode('custom')}
              />
              Other API
            </strong>
            <span class="probe-muted">Any API address, with your own key.</span>
          </label>
        </fieldset>
      </div>
    </li>

    <li>
      <span class="probe-step-num" class:is-done={step2Done} aria-hidden="true">2</span>
      <div class="probe-step-body">
        <header>
          <h2>Pick the model</h2>
        </header>

        {#if probe.mode === 'provider'}
          {#if noProviders}
            <div class="probe-note" data-testid="probe-no-providers-note">
              <AlertTriangle size={18} aria-hidden="true" />
              <div>
                No provider is connected yet.
                <a class="probe-link" href={APP_ROUTES.providers}>Connect a provider</a>
                first, then come back.
              </div>
            </div>
          {:else}
            <div class="probe-fields">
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
                <label for="probe-connection-select">Account</label>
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
          {/if}
        {:else if probe.mode === 'model'}
          <div class="probe-fields">
            <div class="rx-field">
              <label for="probe-gateway-model-select">Model, alias, or combo</label>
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
          <div class="probe-fields probe-fields-custom">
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
              <label for="probe-custom-key">API key</label>
              <input
                id="probe-custom-key"
                type="password"
                autocomplete="off"
                bind:value={probe.customApiKey}
                placeholder="sk-..."
                aria-describedby="probe-custom-key-hint"
              />
              <span class="probe-hint" id="probe-custom-key-hint">
                Kept in memory only. Never saved.
              </span>
            </div>
            <div class="rx-field">
              <label for="probe-custom-model-select">Model</label>
              <div class="probe-combo">
                <SearchableSelect
                  id="probe-custom-model-select"
                  bind:value={probe.selectedCustomModel}
                  options={customModelOptions}
                  placeholder={probe.customModels.length ? 'Select model…' : 'No models yet'}
                  searchPlaceholder="Search fetched models…"
                  emptyMessage="Load models to populate available models."
                  disabled={probe.customModels.length === 0}
                />
                <Button
                  iconOnly
                  icon={RefreshCw}
                  loading={probe.fetchingCustomModels}
                  label={probe.customModels.length > 0 ? 'Reload models' : 'Load models'}
                  class="probe-load-btn"
                  disabled={!probe.customBaseUrl.trim() || !probe.customApiKey.trim()}
                  onclick={() => void probe.loadCustomModels()}
                  data-testid="probe-custom-load-btn"
                />
              </div>
              <span class="probe-hint" id="probe-custom-load-status" role="status">
                {#if probe.fetchingCustomModels}
                  Loading models…
                {:else if probe.customModels.length > 0}
                  {probe.customModels.length} model{probe.customModels.length === 1 ? '' : 's'} found.
                {:else if probe.customBaseUrl.trim() && probe.customApiKey.trim()}
                  Click the icon to load models.
                {:else}
                  Fill in Base URL and API key first.
                {/if}
              </span>
            </div>
          </div>

          {#if probe.customModelsError}
            <div class="probe-note error" role="alert">
              <CircleX size={18} aria-hidden="true" />
              <div>
                {probe.customModelsError}
                <Button
                  unstyled
                  type="button"
                  class="probe-link"
                  onclick={() => void probe.loadCustomModels()}
                >
                  Try again
                </Button>
              </div>
            </div>
          {/if}
        {/if}

        {#if isUnknownModel}
          <div class="probe-note" data-testid="probe-unknown-model-note">
            <AlertTriangle size={18} aria-hidden="true" />
            <div>
              We do not know this model name. Choose the model it should be below. If you skip this,
              the result will be "Can't check", and you still pay for the requests.
            </div>
          </div>
        {/if}

        {#if hasTargetSelected}
          <div class="probe-compare">
            <span>
              {#if probe.expectedIdentity}
                We will compare it with <code>{probe.expectedIdentity.id}</code>.
              {:else}
                No model to compare with yet.
              {/if}
            </span>
            <Button
              unstyled
              type="button"
              class="probe-link"
              aria-expanded={probe.manualClaimOpen}
              aria-controls="probe-advanced-settings"
              onclick={() => (probe.manualClaimOpen = !probe.manualClaimOpen)}
              data-testid="probe-settings-toggle"
            >
              {probe.manualClaimOpen ? 'Hide settings' : 'Change settings'}
            </Button>
          </div>

          {#if probe.manualClaimOpen}
            <div class="probe-advanced" id="probe-advanced-settings" data-testid="probe-advanced-settings">
              <div class="rx-field">
                <label for="probe-claim-select">Model it should be</label>
                <SearchableSelect
                  id="probe-claim-select"
                  bind:value={
                    () => probe.claimOverride || probe.expectedIdentity?.id || '',
                    (val) => {
                      probe.claimOverride = val;
                    }
                  }
                  options={libraryOptions}
                  placeholder={probe.libraryModels.length > 0 ? "I don't know" : 'Reference library not ready'}
                  searchPlaceholder="Search reference model ID…"
                  disabled={probe.libraryModels.length === 0}
                />
                <span class="probe-hint">
                  {probe.claimOverride
                    ? 'Manual override selected.'
                    : probe.expectedIdentity
                      ? 'Filled in from the model name.'
                      : 'Pick the model you expect this endpoint to serve.'}
                </span>
              </div>

              <div class="rx-field">
                <span class="probe-claim-label">API format</span>
                <div class="probe-protocol-strip" role="radiogroup" aria-label="API format">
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
                <span class="probe-hint">Keep the default if you are not sure.</span>
              </div>
            </div>
          {/if}
        {/if}
      </div>
    </li>

    <li>
      <span class="probe-step-num" class:is-done={step3Done} aria-hidden="true">3</span>
      <div class="probe-step-body">
        <header>
          <h2>Run the check</h2>
        </header>
        <p class="probe-muted">
          We ask the model for random numbers, 3 to 9 times, and compare its habits with known
          models. This uses tokens, so your provider may charge you.
        </p>
        <div class="probe-run-row">
          <Button
            variant="primary"
            icon={Play}
            loading={probe.starting}
            loadingLabel="Starting…"
            disabled={!probe.canStart}
            onclick={() => void probe.startProbe()}
            data-testid="probe-start-btn"
          >
            Start check
          </Button>
          {#if disabledReason}
            <span class="probe-muted" data-testid="probe-start-reason">{disabledReason}</span>
          {/if}
        </div>
      </div>
    </li>
  </ol>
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
  </section>
{/if}
