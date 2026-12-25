<script lang="ts">
  import type { HistogramBucket } from '../logic/console-log-view';

  interface Props {
    buckets: ReadonlyArray<HistogramBucket>;
    lineCount: number;
  }

  let { buckets, lineCount }: Props = $props();

  let peak = $derived(Math.max(1, ...buckets.map((b) => b.ok + b.warn + b.error)));
  let totals = $derived(
    buckets.reduce(
      (sum, b) => ({ ok: sum.ok + b.ok, warn: sum.warn + b.warn, error: sum.error + b.error }),
      { ok: 0, warn: 0, error: 0 }
    )
  );

  function share(count: number, bucket: HistogramBucket): string {
    return `${(count / Math.max(1, bucket.ok + bucket.warn + bucket.error)) * 100}%`;
  }
</script>

<div class="cl-hist">
  <div class="cl-hist-top">
    <span><strong>{totals.ok + totals.warn + totals.error}</strong> lines · last 15 min · {lineCount} in buffer</span>
    <span class="cl-legend">
      <span><i class="ok"></i>ok {totals.ok}</span>
      <span><i class="warn"></i>warn {totals.warn}</span>
      <span><i class="error"></i>error {totals.error}</span>
    </span>
  </div>
  <div
    class="cl-bars"
    role="img"
    aria-label={`Volume by level: ${totals.ok} ok, ${totals.warn} warn, ${totals.error} error`}
  >
    {#each buckets as bucket, index (index)}
      {@const total = bucket.ok + bucket.warn + bucket.error}
      <div
        class="cl-col"
        class:empty={total === 0}
        style:height={total === 0 ? undefined : `${(total / peak) * 100}%`}
        title={`${(buckets.length - index) * 30}s ago · ok ${bucket.ok} · warn ${bucket.warn} · error ${bucket.error}`}
      >
        {#if bucket.ok > 0}<span class="ok" style:height={share(bucket.ok, bucket)}></span>{/if}
        {#if bucket.warn > 0}<span class="warn" style:height={share(bucket.warn, bucket)}></span>{/if}
        {#if bucket.error > 0}<span class="error" style:height={share(bucket.error, bucket)}></span>{/if}
      </div>
    {/each}
  </div>
  <div class="cl-axis" aria-hidden="true"><span>−15m</span><span>−10m</span><span>−5m</span><span>now</span></div>
</div>
