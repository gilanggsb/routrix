<script lang="ts">
  import { formatLogTime } from '../logic/console-log-view';
  import type { LogEntry } from '../logic/console-log.ts';

  interface Props {
    entries: ReadonlyArray<LogEntry>;
  }

  let { entries }: Props = $props();
</script>

<div class="cl-table cl-system" role="table" aria-label="System lines">
  <div class="cl-thead" role="rowgroup">
    <div class="cl-tr cl-th" role="row">
      <span role="columnheader">Time</span>
      <span role="columnheader">Level</span>
      <span role="columnheader">Message</span>
    </div>
  </div>
  <div role="rowgroup">
    {#each entries as entry (entry.seq)}
      <div class="cl-tr cl-row-static" role="row">
        <span class="cl-time" role="cell">
          <time datetime={entry.ts}>{formatLogTime(entry.ts)}</time>
        </span>
        <span role="cell"><span class={`cl-level ${entry.level}`}>{entry.level}</span></span>
        <span class="cl-msg" role="cell">
          <span class="cl-source">{entry.source}</span>
          {entry.message}
        </span>
      </div>
    {/each}
  </div>
</div>
