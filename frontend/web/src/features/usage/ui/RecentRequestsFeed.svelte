<script lang="ts">
  import { formatUserDateTime } from '../../../lib/datetime';
  import { formatRelativeAge, type RecentRequestSnapshot } from '../logic/topology';

  interface Props {
    requests: RecentRequestSnapshot[];
    loading?: boolean;
  }

  let { requests, loading = false }: Props = $props();
  let nowMs = $state(Date.now());

  $effect(() => {
    if (requests.length === 0) return;
    nowMs = Date.now();
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 1000);
    return () => clearInterval(timer);
  });
</script>

<section class="rx-card recent-feed-card" aria-labelledby="recent-requests-heading">
  <div class="recent-feed-head">
    <h2 id="recent-requests-heading">Recent Requests</h2>
  </div>

  {#if loading && requests.length === 0}
    <div class="recent-feed-empty">Loading recent requests…</div>
  {:else if requests.length === 0}
    <div class="recent-feed-empty">No requests yet.</div>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="recent-feed-scroll"
      role="region"
      aria-label="Recent request results"
      tabindex="0"
    >
      <table class="recent-feed-table">
        <colgroup>
          <col class="recent-col-dot" />
          <col class="recent-col-model" />
          <col class="recent-col-tokens" />
          <col class="recent-col-when" />
        </colgroup>
        <thead>
          <tr>
            <th scope="col" class="dot-col" aria-label="Status"></th>
            <th scope="col">Model</th>
            <th scope="col" class="num">In / Out</th>
            <th scope="col" class="num">When</th>
          </tr>
        </thead>
        <tbody>
          {#each requests as req, index (`${req.timestamp}-${index}`)}
            {@const ok = req.status < 400}
            <tr>
              <td class="dot-col">
                <span class="recent-dot" class:ok class:err={!ok} title={`HTTP ${req.status}`}></span>
              </td>
              <td class="recent-model" title={req.requestedModel ? `${req.model ?? ''} (via ${req.requestedModel})` : (req.model ?? '')}>
                <span class="recent-model-name">{req.model || '—'}</span>
                {#if req.requestedModel}
                  <span class="via-badge compact">via {req.requestedModel}</span>
                {/if}
              </td>
              <td class="num">
                <div class="recent-tokens">
                  <span class="tok-in">{req.promptTokens.toLocaleString('en-US')}↑</span>
                  <span class="tok-out">{req.completionTokens.toLocaleString('en-US')}↓</span>
                </div>
              </td>
              <td class="num recent-when" title={formatUserDateTime(req.timestamp)}>
                {formatRelativeAge(req.timestamp, nowMs)}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>
