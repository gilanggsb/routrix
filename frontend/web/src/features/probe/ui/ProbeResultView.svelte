<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    ChevronDown,
    CircleHelp,
    CircleX,
    Info,
    RefreshCw
  } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    PROBE_ACCURACY_SUMMARY,
    describeVerdict,
    isStoppedWithoutResult,
    protocolLabel,
    verdictLabel,
    verdictTone,
    type ProbeRunSnapshot,
    type VerdictLevel
  } from '../logic/probe-pure';
  import type { ProbeState } from '../state/probe-state.svelte';

  interface Props {
    state: ProbeState;
    run: ProbeRunSnapshot;
  }

  let { state: probe, run }: Props = $props();

  function verdictIcon(level: VerdictLevel) {
    switch (level) {
      case 'verified':
      case 'twin_match':
        return CheckCircle2;
      case 'same_family':
      case 'likely_substituted':
      case 'inconsistent':
        return AlertTriangle;
      case 'failed':
        return CircleX;
      default:
        return CircleHelp;
    }
  }

  let v = $derived(run.verdict!);
  let stopped = $derived(isStoppedWithoutResult(run));
  let tone = $derived(stopped ? 'muted' : verdictTone(v.level));
  let BadgeIcon = $derived(stopped ? CircleHelp : verdictIcon(v.level));
  let desc = $derived(describeVerdict(run));

  let roundCount = $derived(
    run.rounds.length > 0 ? run.rounds.length : Math.max(1, run.currentRound)
  );
  let validTotal = $derived(run.rounds.reduce((acc, r) => acc + r.validSamples, 0));
  let totalSamples = $derived(run.rounds.reduce((acc, r) => acc + r.totalSamples, 0));
  let validText = $derived(`${validTotal} of ${totalSamples}`);

  let roundsWithResults = $derived(
    run.rounds.filter((r) => (r.analysis?.results?.length ?? 0) > 0)
  );

  let errorItems = $derived.by(() => {
    const sampleErrs = run.samples
      .filter((s) => Boolean(s.error))
      .map((s) => ({ label: `Question ${s.index + 1}`, message: s.error! }));
    if (sampleErrs.length > 0) return sampleErrs;

    const roundErrs = run.rounds
      .filter((r) => Boolean(r.error))
      .map((r) => ({ label: `Round ${r.round}`, message: r.error! }));
    if (roundErrs.length > 0) return roundErrs;
    if (stopped) return [];

    return [
      {
        label: 'Details',
        message: v.reason || run.error || 'The provider did not send any usable answer.'
      }
    ];
  });

  function isExpectedCandidate(model: string): boolean {
    const claim = run.claim.trim().toLowerCase();
    return Boolean(claim && model.toLowerCase() === claim);
  }

  // A partial round has no probability: show the ranking only, never a made-up 0%.
  function candPct(probability: number | null): number | null {
    if (probability === null || !Number.isFinite(probability)) return null;
    return Math.round(probability * 100);
  }
</script>

<div class="probe-result-stack" data-testid="probe-result-card">
  {#if probe.conflictRunId}
    <div class="rx-banner error" role="alert" data-testid="probe-rerun-error">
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
    <div data-testid="probe-rerun-error">
      <StatusBanner errorMsg={probe.errorMsg} />
    </div>
  {/if}

  <section class={`rx-card probe-result-card probe-summary-card tone-${tone}`} aria-label="Summary">
    <div class="probe-result-top">
      <div>
        <div class="probe-result-meta">
          <span class={`probe-verdict-badge tone-${tone}`}>
            <BadgeIcon size={16} aria-hidden="true" />
            <span>{stopped ? 'Stopped' : verdictLabel(v.level)}</span>
          </span>
          <strong>{desc.sure}</strong>
          <span class="probe-muted">
            {#if run.status === 'cancelled' && !stopped}Stopped early · {/if}{roundCount} of up to 3 rounds ({validText} valid)
          </span>
        </div>
        <p class="probe-result-label">Checked model</p>
        <p class="probe-result-model">{run.target}</p>
      </div>

      <div class="probe-result-actions">
        {#if probe.canRerun}
          <Button
            variant="secondary"
            icon={RefreshCw}
            loading={probe.starting}
            loadingLabel="Starting…"
            onclick={() => void probe.rerun()}
            data-testid="probe-rerun-btn"
          >
            Re-run
          </Button>
        {/if}
        <Button
          variant="primary"
          disabled={probe.starting}
          onclick={() => probe.resetRun()}
          data-testid="probe-another-btn"
        >
          Probe Another
        </Button>
      </div>
    </div>

    <p class="probe-result-sentence">{desc.sentence}</p>

    <dl class="probe-summary-dl">
      <div>
        <dt>Expected</dt>
        <dd class="mono">{run.claim || 'Not set'}</dd>
      </div>
      <div>
        <dt>Behaves like</dt>
        <dd class={`mono tone-text-${tone}`}>{desc.behavesLike}</dd>
      </div>
      <div>
        <dt>API format</dt>
        <dd>{protocolLabel(run.protocol)}</dd>
      </div>
      <div>
        <dt>Valid answers</dt>
        <dd class="mono">{validText}</dd>
      </div>
    </dl>
  </section>

  <section class="rx-card probe-result-card" aria-label="Evidence">
    {#if roundsWithResults.length > 0}
      <div class="probe-result-top">
        <h2>Closest known models</h2>
        <span class="probe-muted">Behavioral fingerprint similarity</span>
      </div>

      <div class="probe-rounds">
        {#each roundsWithResults as round, idx (round.round)}
          {@const ranked = round.analysis?.results.slice(0, 3) ?? []}
          {@const top = ranked[0]}
          {@const topPct = top ? candPct(top.probability) : null}
          <details
            class="probe-round"
            open={idx === roundsWithResults.length - 1}
            data-testid={`probe-round-${round.round}`}
          >
            <summary>
              <strong>Round {round.round}</strong>
              <code class="probe-muted">{top?.model ?? ''}</code>
              <span class="mono">{topPct !== null ? `${topPct}%` : 'No %'}</span>
              <ChevronDown size={16} class="probe-round-chev" aria-hidden="true" />
            </summary>
            <div class="probe-round-body">
              {#if ranked.every((c) => candPct(c.probability) === null)}
                <p class="probe-muted">
                  Not enough valid answers in this round for a percentage. The order is only a rough hint.
                </p>
              {/if}
              <ol class="probe-rank-list">
                {#each ranked as cand (cand.model)}
                  {@const pct = candPct(cand.probability)}
                  <li>
                    <div class="probe-rank-name">
                      <code>{cand.model}</code>
                      {#if isExpectedCandidate(cand.model)}
                        <span class="probe-expected-tag">Expected</span>
                      {/if}
                    </div>
                    {#if pct !== null}
                      <span class="probe-rank-pct mono">{pct}%</span>
                      <div class="probe-rank-bar">
                        <i style={`width: ${Math.max(pct, 2)}%;`}></i>
                      </div>
                    {/if}
                  </li>
                {/each}
              </ol>
            </div>
          </details>
        {/each}
      </div>
    {:else if errorItems.length > 0}
      <h2>What went wrong</h2>
      <ul class="probe-errs">
        {#each errorItems as item}
          <li>
            <span>{item.label}</span>
            <span class="probe-muted">{item.message}</span>
          </li>
        {/each}
      </ul>
    {/if}

    <details class="probe-accuracy">
      <summary>
        <Info size={16} aria-hidden="true" />
        <span>How accurate is this?</span>
        <ChevronDown size={16} class="probe-accuracy-chev" aria-hidden="true" />
      </summary>
      <p class="probe-muted">
        {PROBE_ACCURACY_SUMMARY} Only models in the reference list can be recognized. A provider
        that spots these test questions can still fool the check.
      </p>
    </details>
  </section>
</div>
