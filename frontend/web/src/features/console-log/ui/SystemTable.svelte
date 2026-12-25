<script lang="ts">
  import { formatLogTime } from '../logic/console-log-view';
  import type { LogEntry } from '../logic/console-log.ts';

  interface Props {
    entries: ReadonlyArray<LogEntry>;
    selectedSeq: number | null;
    onselect: (seq: number) => void;
  }

  let { entries, selectedSeq, onselect }: Props = $props();

  function onKeydown(event: KeyboardEvent, seq: number) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      onselect(seq);
    }
  }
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
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="cl-tr cl-row-static"
        class:selected={entry.seq === selectedSeq}
        role="row"
        tabindex="0"
        data-system-seq={entry.seq}
        aria-current={entry.seq === selectedSeq ? 'true' : undefined}
        onclick={() => onselect(entry.seq)}
        onkeydown={(event) => onKeydown(event, entry.seq)}
      >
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
