<script lang="ts">
  import type { ProxyPool } from '../../../lib/api-client';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import { proxyPoolTestKey } from '../logic/proxy-pools-pure';

  interface Props {
    pools: ProxyPool[];
    loading: boolean;
    busy?: boolean;
    ui?: ActionState;
    ontest: (id: string) => void;
    onedit: (item: ProxyPool) => void;
    ondelete: (id: string) => void;
  }

  let { pools, loading, busy = false, ui, ontest, onedit, ondelete }: Props = $props();
</script>

<section class="rx-card" aria-labelledby="pool-list-heading">
  <h2 id="pool-list-heading">Configured Proxy Pools</h2>
  {#if loading}
    <p class="rx-muted">Loading proxy pools…</p>
  {:else if pools.length === 0}
    <p class="rx-muted">No proxy pools configured.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>Proxy URL</th>
            <th>Credentials</th>
            <th>Test</th>
            <th>Status</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each pools as item}
            {@const rowTesting = ui ? isPending(ui, proxyPoolTestKey(item.id)) : false}
            <tr>
              <td class="rx-mono">{item.id}</td>
              <td class="rx-mono">{item.data.proxyUrl ?? '-'}</td>
              <td>
                {#if item.data.password}
                  <span class="rx-badge redacted">password: {item.data.password}</span>
                {:else}
                  <span class="rx-muted">none</span>
                {/if}
              </td>
              <td>
                {#if item.testStatus}
                  <span class="rx-badge">{item.testStatus}</span>
                {:else}
                  <span class="rx-muted">untested</span>
                {/if}
              </td>
              <td>
                <span class="rx-badge" class:ok={item.isActive} class:off={!item.isActive}>
                  {item.isActive ? 'active' : 'disabled'}
                </span>
              </td>
              <td>
                <div class="pool-actions">
                  <button
                    class="rx-btn secondary small"
                    type="button"
                    disabled={busy}
                    onclick={() => ontest(item.id)}
                  >
                    Test
                  </button>
                  <button
                    class="rx-btn secondary small"
                    type="button"
                    disabled={rowTesting}
                    onclick={() => onedit(item)}
                  >
                    Edit
                  </button>
                  <button
                    class="rx-btn danger small"
                    type="button"
                    disabled={rowTesting}
                    onclick={() => ondelete(item.id)}
                  >
                    Delete
                  </button>
                </div>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>
