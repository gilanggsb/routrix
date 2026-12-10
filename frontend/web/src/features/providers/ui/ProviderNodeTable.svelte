<script lang="ts">
  import type { ProviderNode } from '../../../lib/api-client';

  interface Props {
    nodes: ProviderNode[];
    loading: boolean;
    busy?: boolean;
    ontest: (id: string) => void;
    onedit: (item: ProviderNode) => void;
    ondelete: (id: string) => void;
  }

  let { nodes, loading, busy = false, ontest, onedit, ondelete }: Props = $props();
</script>

<section class="rx-card" aria-labelledby="node-list-heading">
  <h2 id="node-list-heading">Provider Nodes</h2>
  {#if loading}
    <p class="rx-muted">Loading provider nodes…</p>
  {:else if nodes.length === 0}
    <p class="rx-muted">No provider nodes configured.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>Name</th>
            <th>Type</th>
            <th>Base URL</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each nodes as node}
            <tr>
              <td class="rx-mono">{node.id}</td>
              <td>{node.name}</td>
              <td><span class="rx-badge">{node.type}</span></td>
              <td class="rx-mono">{node.data.baseUrl ?? '-'}</td>
              <td>
                <div class="node-actions">
                  <button
                    class="rx-btn secondary small"
                    type="button"
                    disabled={busy}
                    onclick={() => ontest(node.id)}
                  >
                    Test
                  </button>
                  <button class="rx-btn secondary small" type="button" onclick={() => onedit(node)}>
                    Edit
                  </button>
                  <button class="rx-btn danger small" type="button" onclick={() => ondelete(node.id)}>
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
