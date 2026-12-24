<script lang="ts">
  import { formatCount, type Split } from '../logic/findings';

  let { totals }: { totals: Split } = $props();
</script>

<div class="kpis">
  <div class="kpi"><span class="t">Total findings</span><span class="n">{formatCount(totals.total)}</span></div>
  <div class="kpi"><span class="t"><i class="sw b"></i>Blocked</span><span class="n">{formatCount(totals.blocked)}</span></div>
  <div class="kpi"><span class="t"><i class="sw r"></i>Redacted</span><span class="n">{formatCount(totals.redacted)}</span></div>
  <div class="kpi"><span class="t"><i class="sw l"></i>Log only</span><span class="n">{formatCount(totals.logOnly)}</span></div>
</div>

<div class="legend" aria-hidden="true">
  <span><i class="sw b"></i>Blocked</span>
  <span><i class="sw r"></i>Redacted</span>
  <span><i class="sw l"></i>Log only</span>
</div>

<style>
  .kpis {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 1rem;
  }

  .kpi {
    display: grid;
    gap: 0.25rem;
    padding: 1rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.85rem;
    background: var(--rx-surface);
    min-width: 0;
  }

  .kpi .n {
    font-size: 1.7rem;
    font-weight: 800;
    color: #fff;
    font-variant-numeric: tabular-nums;
  }

  .kpi .t {
    font-size: 0.82rem;
    color: var(--rx-text-muted);
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  .sw {
    display: inline-block;
    width: 0.65rem;
    height: 0.65rem;
    border-radius: 2px;
    flex: none;
  }

  .sw.b {
    background: var(--rx-danger);
  }

  .sw.r {
    background: var(--rx-accent);
  }

  .sw.l {
    background: var(--rx-slate-bar);
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 0.9rem;
    font-size: 0.8rem;
    color: var(--rx-text-muted);
  }

  .legend span {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
  }

  @media (max-width: 860px) {
    .kpis {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @media (max-width: 480px) {
    .kpi .n {
      font-size: 1.4rem;
    }
  }
</style>
