<script lang="ts">
  import { ACTION_LABELS, STACK_ORDER } from '../logic/findings-chart';
</script>

<!-- Same order as the stack, bottom to top. Colors come from the chart vars on the tab. -->
<ul class="legend" aria-label="Legend">
  {#each STACK_ORDER as action (action)}
    <li><i class="sw {action}"></i>{ACTION_LABELS[action]}</li>
  {/each}
</ul>

<style>
  .legend {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem 0.9rem;
    font-size: 0.8rem;
    color: var(--rx-text-soft);
  }

  .legend li {
    display: inline-flex;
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

  .sw.logOnly {
    background: var(--viz-log);
  }

  .sw.redacted {
    background: var(--viz-redact);
  }

  .sw.blocked {
    background: var(--viz-block);
  }
</style>
