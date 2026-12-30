<script lang="ts">
  import { formatDuration, formatLogTime, type RequestGroup } from '../logic/console-log-view';
  import { requestStatusTone, SLOW_REQUEST_MS } from '../logic/console-log-page';

  interface Props {
    groups: ReadonlyArray<RequestGroup>;
    selectedId: string | null;
    onselect: (id: string) => void;
  }

  let { groups, selectedId, onselect }: Props = $props();

  function onKeydown(event: KeyboardEvent, id: string) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      onselect(id);
    }
  }
</script>

<div class="cl-table" role="table" aria-label="Requests">
  <div class="cl-thead" role="rowgroup">
    <div class="cl-tr cl-th" role="row">
      <span role="columnheader">Time</span>
      <span role="columnheader">Status</span>
      <span role="columnheader">Model</span>
      <span role="columnheader">API key</span>
      <span role="columnheader" class="cl-num">Latency</span>
    </div>
  </div>
  <div role="rowgroup">
    {#each groups as group (group.id)}
      {@const tone = requestStatusTone(group.status)}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="cl-tr cl-row"
        class:selected={group.id === selectedId}
        role="row"
        tabindex="0"
        data-request-id={group.id}
        aria-current={group.id === selectedId ? 'true' : undefined}
        onclick={() => onselect(group.id)}
        onkeydown={(event) => onKeydown(event, group.id)}
      >
        <span class="cl-time" role="cell">
          <time datetime={group.startedAt}>{formatLogTime(group.startedAt)}</time>
        </span>
        <span class="cl-status" role="cell">
          <span class={`cl-pill ${tone}`}>
            <i aria-hidden="true"></i>{group.status ?? 'pending'}
          </span>
        </span>
        <span class="cl-model" role="cell">{group.model || 'unknown'}</span>
        <span class="cl-key" role="cell">{group.apiKey || 'no key'}</span>
        <span
          class="cl-num cl-latency"
          class:slow={group.latencyMs !== null && group.latencyMs >= SLOW_REQUEST_MS}
          role="cell"
        >
          {group.latencyMs === null ? '-' : formatDuration(group.latencyMs)}
        </span>
      </div>
    {/each}
  </div>
</div>
