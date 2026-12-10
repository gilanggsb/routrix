<script lang="ts">
  import type { ProxyPool } from '../../../lib/api-client';

  interface Props {
    pools: ProxyPool[];
    loading: boolean;
    onedit: (item: ProxyPool) => void;
    ondelete: (id: string) => void;
  }

  let { pools, loading, onedit, ondelete }: Props = $props();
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
            <th>Status</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each pools as item}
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
                <span class="rx-badge" class:ok={item.isActive} class:off={!item.isActive}>
                  {item.isActive ? 'active' : 'disabled'}
                </span>
              </td>
              <td>
                <div class="pool-actions">
                  <button class="rx-btn secondary small" type="button" onclick={() => onedit(item)}>
                    Edit
                  </button>
                  <button class="rx-btn danger small" type="button" onclick={() => ondelete(item.id)}>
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
