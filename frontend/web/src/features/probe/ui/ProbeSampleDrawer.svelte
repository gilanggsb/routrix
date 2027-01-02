<script lang="ts">
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { formatSampleDuration, sampleDrawerStatusText } from '../logic/probe-pure';
  import type { ProbeState } from '../state/probe-state.svelte';

  interface Props {
    state: ProbeState;
  }

  let { state: probe }: Props = $props();

  let displayRound = $derived(
    probe.sampleDetail?.round ?? Math.max(1, probe.activeRun?.currentRound ?? 1)
  );

  let drawerTitle = $derived(
    probe.sampleDrawerIndex !== null
      ? `Question ${probe.sampleDrawerIndex + 1} · Round ${displayRound}`
      : 'Question details'
  );

  let sample = $derived(probe.activeSampleProgress);

  let isSampleActive = $derived(
    !probe.sampleRunFinished &&
      sample !== null &&
      (sample.state === 'queued' || sample.state === 'waiting' || sample.state === 'streaming')
  );

  let elapsedText = $derived.by(() => {
    if (!probe.sampleDetail) return '—';
    const base = formatSampleDuration(probe.sampleDetail.elapsedMs);
    return isSampleActive ? `${base} so far` : base;
  });

  let firstReplyText = $derived.by(() => {
    if (!probe.sampleDetail) return '—';
    return probe.sampleDetail.firstReplyMs === null
      ? 'Not yet'
      : formatSampleDuration(probe.sampleDetail.firstReplyMs);
  });

  let numbersText = $derived(
    sample ? `${sample.parsedCount} of ${sample.expectedCount}` : '—'
  );
</script>

<ModalDialog
  open={probe.sampleDrawerOpen}
  title={drawerTitle}
  placement="drawer"
  onclose={() => probe.closeSampleDrawer()}
>
  <div class="probe-sample-drawer" data-testid="probe-sample-drawer">
    <StatusBanner errorMsg={probe.sampleDetailError} />

    {#if sample?.error}
      <StatusBanner errorMsg={sample.error} />
    {/if}

    <dl class="probe-sample-facts">
      <div>
        <dt>Status</dt>
        <dd>{sample ? sampleDrawerStatusText(sample.state) : '—'}</dd>
      </div>
      <div>
        <dt>Numbers</dt>
        <dd class="probe-mono">{numbersText}</dd>
      </div>
      <div>
        <dt>Time</dt>
        <dd class="probe-mono">{elapsedText}</dd>
      </div>
      <div>
        <dt>First reply after</dt>
        <dd class="probe-mono">{firstReplyText}</dd>
      </div>
    </dl>

    {#if sample && sample.expectedCount > 0}
      <progress
        class="probe-progress"
        value={sample.parsedCount}
        max={sample.expectedCount}
        aria-label="Numbers received"
      >
        {numbersText}
      </progress>
    {/if}

    <section class="probe-sample-section">
      <h3>What we asked</h3>
      <div class="probe-sample-box probe-mono" data-testid="probe-sample-prompt">
        {#if probe.sampleDetail}
          {probe.sampleDetail.prompt}
        {:else if probe.sampleDetailLoading}
          <span class="probe-muted">Loading…</span>
        {:else}
          <span class="probe-muted">Unavailable.</span>
        {/if}
      </div>
    </section>

    <section class="probe-sample-section">
      <h3>Answer so far</h3>
      <div class="probe-sample-box probe-mono" data-testid="probe-sample-answer">
        {#if probe.sampleDetail}
          {#if probe.sampleDetail.text}
            {probe.sampleDetail.text}
          {:else}
            <span class="probe-muted">Nothing yet. The model may still be thinking.</span>
          {/if}
        {:else if probe.sampleDetailLoading}
          <span class="probe-muted">Loading…</span>
        {:else}
          <span class="probe-muted">Unavailable.</span>
        {/if}
      </div>
      {#if probe.sampleDetail?.textTruncated}
        <p class="probe-muted" data-testid="probe-sample-truncated">
          Only the first part of the answer is shown.
        </p>
      {/if}
    </section>

    {#if probe.sampleRunFinished}
      <p class="probe-muted" data-testid="probe-sample-finished">
        This check has finished.
      </p>
    {:else}
      <p class="probe-muted">Shown only while this check runs. Not saved.</p>
    {/if}
  </div>
</ModalDialog>
