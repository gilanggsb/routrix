<script lang="ts">
  import type { ApiKeyMeta } from '../../../lib/api-client';

  interface Props {
    apiKeys: ApiKeyMeta[];
    loading: boolean;
    onedit: (item: ApiKeyMeta) => void;
    ondelete: (id: string) => void;
  }

  let { apiKeys, loading, onedit, ondelete }: Props = $props();
</script>

<section class="rx-card" aria-labelledby="key-list-heading">
  <h2 id="key-list-heading">Stored Keys (Metadata Only)</h2>
  {#if loading}
    <p class="rx-muted">Loading API keys…</p>
  {:else if apiKeys.length === 0}
    <p class="rx-muted">No API keys configured.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>Name</th>
            <th>Secret</th>
            <th>Status</th>
            <th>Access Policy</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each apiKeys as item}
            <tr>
              <td class="rx-mono">{item.id}</td>
              <td>{item.name}</td>
              <td><span class="rx-badge redacted">[REDACTED]</span></td>
              <td>
                <span class="rx-badge" class:ok={item.isActive} class:off={!item.isActive}>
                  {item.isActive ? 'active' : 'disabled'}
                </span>
              </td>
              <td class="rx-mono">
                {item.accessRestricted ? item.accessAllow || '(none allowed)' : 'unrestricted'}
              </td>
              <td>
                <div class="key-actions">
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
