<script lang="ts">
  import type { ProviderConnection } from '../../../lib/api-client';

  interface Props {
    connections: ProviderConnection[];
    loading: boolean;
    busy?: boolean;
    ontest: (id: string) => void;
    onedit: (item: ProviderConnection) => void;
    ondelete: (id: string) => void;
  }

  let { connections, loading, busy = false, ontest, onedit, ondelete }: Props = $props();
</script>

<section class="rx-card" aria-labelledby="conn-list-heading">
  <h2 id="conn-list-heading">Provider Connections</h2>
  {#if loading}
    <p class="rx-muted">Loading provider connections…</p>
  {:else if connections.length === 0}
    <p class="rx-muted">No provider connections configured.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>Name</th>
            <th>Provider</th>
            <th>Base URL</th>
            <th>Credentials</th>
            <th>Status</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each connections as item}
            <tr>
              <td class="rx-mono">{item.id}</td>
              <td>{item.name}</td>
              <td><span class="rx-badge">{item.provider}</span></td>
              <td class="rx-mono">{item.data.baseUrl ?? '-'}</td>
              <td>
                <div class="secret-list">
                  {#if item.data.apiKey}
                    <span class="rx-badge redacted">apiKey: {item.data.apiKey}</span>
                  {/if}
                  {#if item.data.accessToken}
                    <span class="rx-badge redacted">token: {item.data.accessToken}</span>
                  {/if}
                </div>
              </td>
              <td>
                <span class="rx-badge" class:ok={item.isActive} class:off={!item.isActive}>
                  {item.isActive ? 'active' : 'disabled'}
                </span>
              </td>
              <td>
                <div class="node-actions">
                  <button
                    class="rx-btn secondary small"
                    type="button"
                    disabled={busy}
                    onclick={() => ontest(item.id)}
                  >
                    Test
                  </button>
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
