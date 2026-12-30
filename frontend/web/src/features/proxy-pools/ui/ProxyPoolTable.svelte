<script lang="ts">
  import type { ProxyPool } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import {
    isProxyPoolRowLocked,
    proxyPoolDeleteKey,
    proxyPoolTestKey
  } from '../logic/proxy-pools';

  interface Props {
    pools: ProxyPool[];
    loading: boolean;
    ui: ActionState;
    ontest: (id: string) => void;
    onedit: (item: ProxyPool) => void;
    ondelete: (id: string) => void;
  }

  let { pools, loading, ui, ontest, onedit, ondelete }: Props = $props();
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
            {@const rowLocked = isProxyPoolRowLocked(ui, item.id)}
            {@const rowTesting = isPending(ui, proxyPoolTestKey(item.id))}
            {@const rowDeleting = isPending(ui, proxyPoolDeleteKey(item.id))}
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
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={rowLocked}
                    loading={rowTesting}
                    loadingLabel="Testing…"
                    onclick={() => ontest(item.id)}
                  >
                    Test
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={rowLocked}
                    onclick={() => onedit(item)}
                  >
                    Edit
                  </Button>
                  <Button
                    variant="danger"
                    size="sm"
                    disabled={rowLocked}
                    loading={rowDeleting}
                    loadingLabel="Deleting…"
                    onclick={() => ondelete(item.id)}
                  >
                    Delete
                  </Button>
                </div>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>
