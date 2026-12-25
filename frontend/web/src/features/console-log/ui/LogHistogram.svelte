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
    <span>{lineCount} lines in buffer</span>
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
      <div class="cl-col" style:height={`${((bucket.ok + bucket.warn + bucket.error) / peak) * 100}%`}>
        {#if bucket.ok > 0}<span class="ok" style:height={share(bucket.ok, bucket)}></span>{/if}
        {#if bucket.warn > 0}<span class="warn" style:height={share(bucket.warn, bucket)}></span>{/if}
        {#if bucket.error > 0}<span class="error" style:height={share(bucket.error, bucket)}></span>{/if}
      </div>
    {/each}
  </div>
</div>
