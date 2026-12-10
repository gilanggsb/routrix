<script lang="ts">
  import type { RequestDetailItem } from '../../../lib/api-client';
  import { formatDetailJson, toggleSelectedDetail } from '../logic/usage-pure';

  interface Props {
    details: RequestDetailItem[];
    loading: boolean;
  }

  let { details, loading }: Props = $props();
  let selectedDetail: RequestDetailItem | null = $state(null);
</script>

<section class="rx-card" aria-labelledby="details-heading">
  <h2 id="details-heading">Sanitized Request Details</h2>
  {#if loading}
    <p class="rx-muted">Loading sanitized request details…</p>
  {:else if details.length === 0}
    <p class="rx-muted">No request details captured.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>Detail ID</th>
            <th>Timestamp</th>
            <th>Model</th>
            <th>Status</th>
            <th>Inspect</th>
          </tr>
        </thead>
        <tbody>
          {#each details as det}
            <tr>
              <td class="rx-mono">{det.id}</td>
              <td class="rx-mono">{det.timestamp}</td>
              <td class="rx-mono">{det.model ?? '-'}</td>
              <td><span class="rx-badge">{det.status}</span></td>
              <td>
                <button
                  class="rx-btn secondary small"
                  type="button"
                  onclick={() => (selectedDetail = toggleSelectedDetail(selectedDetail, det))}
                >
                  {selectedDetail?.id === det.id ? 'Hide JSON' : 'Inspect JSON'}
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    {#if selectedDetail}
      <pre class="detail-json">{formatDetailJson(selectedDetail)}</pre>
    {/if}
  {/if}
</section>
