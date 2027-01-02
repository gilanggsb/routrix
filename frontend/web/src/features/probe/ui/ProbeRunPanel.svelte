<script lang="ts">
  import { AlertTriangle, ChevronRight, CircleX, Play, RefreshCw } from '@lucide/svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import Button from '../../dashboard/components/Button.svelte';
  import SearchableSelect, {
    type SearchableSelectOption
  } from '../../dashboard/components/SearchableSelect.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    type ProbeProtocol,
    type SampleProgress
  } from '../logic/probe-pure';
  import type { ProbeState } from '../state/probe-state.svelte';
  import ProbeResultView from './ProbeResultView.svelte';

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
    probe.libraryModels.length > 0
      ? [
          { value: '', label: "I don't know" },
          ...probe.libraryModels.map((m) => ({
            value: m.id,
            label: m.displayName,
            meta: m.id
          }))
        ]
      : []
  );

  let isRunning = $derived(
    probe.activeRun !== null &&
      (probe.activeRun.status === 'preparing' ||
        probe.activeRun.status === 'running' ||
        (probe.activeRun.status === 'cancelled' && probe.activeRun.verdict === null))
  );

  let showResultView = $derived(
    probe.activeRun !== null && !isRunning && probe.activeRun.verdict !== null
  );

  let finishedWithoutVerdict = $derived(
    probe.activeRun !== null && !isRunning && probe.activeRun.verdict === null
  );

  let setupErrorMsg = $derived(
    probe.errorMsg ||
      (finishedWithoutVerdict
        ? (probe.activeRun?.error || 'The check finished without a verdict. Please try again.')
        : '')
  );

  function sampleStatusText(sample: SampleProgress): string {
    switch (sample.state) {
      case 'complete':
        return 'Answered';
      case 'streaming':
        return sample.expectedCount > 0
          ? `Answering, ${sample.parsedCount} of ${sample.expectedCount} numbers`
          : 'Answering…';
      case 'waiting':
        return 'Waiting';
      case 'queued':
        return 'Queued';
      case 'failed':
        return sample.error ? `Failed: ${sample.error}` : 'Failed';
    }
  }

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

  let doneSamplesCount = $derived(
    probe.activeRun
      ? probe.activeRun.samples.filter(
          (s) => s.state === 'complete' || s.state === 'failed'
        ).length
      : 0
  );
</script>

{#if showResultView && probe.activeRun}
  <ProbeResultView state={probe} run={probe.activeRun} />
{:else}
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
  {:else if setupErrorMsg}
    <div class="probe-setup-banner">
      <StatusBanner errorMsg={setupErrorMsg} />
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
                    () => (probe.claimOverride ? probe.claimOverride : probe.expectedIdentity?.id ?? ''),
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

{#if isRunning && probe.activeRun}
  {@const run = probe.activeRun}
  <section class="rx-card probe-result-card" aria-label="Check in progress" data-testid="probe-result-card">
    <div class="probe-running-header">
      <div>
        <h2>Checking the model</h2>
        <p class="probe-muted">
          Round {Math.max(1, run.currentRound)} of up to 3. You can stop at any time.
        </p>
      </div>
      <Button
        variant="danger"
        loading={probe.cancelling || run.status === 'cancelled'}
        loadingLabel="Stopping…"
        disabled={run.status === 'cancelled'}
        onclick={() => void probe.cancelActiveRun()}
        data-testid="probe-stop-btn"
      >
        Stop check
      </Button>
    </div>

    {#if run.samples.length > 0}
      <progress
        class="probe-progress"
        value={doneSamplesCount}
        max={run.samples.length}
        aria-label="Answers received"
      >
        {doneSamplesCount} of {run.samples.length}
      </progress>
      <ul class="probe-qs" role="status" aria-live="polite">
        {#each run.samples as sample (sample.index)}
          <li>
            <Button
              unstyled
              type="button"
              class="probe-q-btn"
              aria-haspopup="dialog"
              onclick={() => probe.openSampleDrawer(sample.index)}
              data-testid={`probe-sample-btn-${sample.index}`}
            >
              <strong>Question {sample.index + 1}</strong>
              <span class="probe-muted">{sampleStatusText(sample)}</span>
              <ChevronRight size={16} aria-hidden="true" />
            </Button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="probe-muted" role="status" aria-live="polite">
        Preparing reference data and challenges…
      </p>
    {/if}
  </section>
{/if}
{/if}
