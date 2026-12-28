<script lang="ts">
  import { formatCount, type DayRow } from '../logic/findings';
  import { formatDay } from '../logic/findings-chart';

  let { days }: { days: DayRow[] } = $props();

  let sum = $derived(
    days.reduce(
      (acc, d) => ({
        blocked: acc.blocked + d.split.blocked,
        redacted: acc.redacted + d.split.redacted,
        logOnly: acc.logOnly + d.split.logOnly,
        total: acc.total + d.split.total
      }),
      { blocked: 0, redacted: 0, logOnly: 0, total: 0 }
    )
  );
</script>

<div class="table-wrap">
  <table aria-label="Findings per day">
    <thead>
      <tr><th scope="col">Day</th><th scope="col">Blocked</th><th scope="col">Redacted</th><th scope="col">Log only</th><th scope="col">Total</th></tr>
    </thead>
    <tbody>
      {#each days as d (d.day)}
        <tr>
          <th scope="row">{formatDay(d.day)}</th>
          <td>{formatCount(d.split.blocked)}</td>
          <td>{formatCount(d.split.redacted)}</td>
          <td>{formatCount(d.split.logOnly)}</td>
          <td>{formatCount(d.split.total)}</td>
        </tr>
      {/each}
    </tbody>
    <tfoot>
      <tr>
        <th scope="row">All days</th>
        <td>{formatCount(sum.blocked)}</td>
        <td>{formatCount(sum.redacted)}</td>
        <td>{formatCount(sum.logOnly)}</td>
        <td>{formatCount(sum.total)}</td>
      </tr>
    </tfoot>
  </table>
</div>

<style>
  .table-wrap {
    max-height: 18rem;
    overflow: auto;
    border: 1px solid var(--rx-border);
    border-radius: 0.5rem;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.82rem;
    font-variant-numeric: tabular-nums;
  }

  th,
  td {
    padding: 0.4rem 0.6rem;
    text-align: right;
    border-bottom: 1px solid var(--rx-border);
    color: var(--rx-text);
  }

  th:first-child {
    text-align: left;
  }

  thead th {
    position: sticky;
    top: 0;
    background: var(--rx-surface-solid);
    color: var(--rx-text-muted);
    font-weight: 700;
  }

  tbody th {
    font-weight: 400;
    color: var(--rx-text-soft);
  }

  tfoot th,
  tfoot td {
    position: sticky;
    bottom: 0;
    background: var(--rx-surface-solid);
    color: #fff;
    font-weight: 800;
    border-bottom: 0;
  }
</style>
