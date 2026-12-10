<script lang="ts">
  import type { ComboItem } from '../../../lib/api-client';

  interface Props {
    combos: ComboItem[];
    loading: boolean;
    onedit: (item: ComboItem) => void;
    ondelete: (id: string) => void;
  }

  let { combos, loading, onedit, ondelete }: Props = $props();
</script>

<section class="rx-card" aria-labelledby="combo-list-heading">
  <h2 id="combo-list-heading">Combos</h2>
  {#if loading}
    <p class="rx-muted">Loading combos…</p>
  {:else if combos.length === 0}
    <p class="rx-muted">No combos configured.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>Name</th>
            <th>Strategy</th>
            <th>Models</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each combos as item}
            <tr>
              <td class="rx-mono">{item.id}</td>
              <td>{item.name}</td>
              <td><span class="rx-badge">{item.kind}</span></td>
              <td class="rx-mono">{JSON.stringify(item.models)}</td>
              <td>
                <div class="row-actions">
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
