<script lang="ts">
  interface Props {
    aliases: Record<string, string>;
    loading: boolean;
    ondelete: (alias: string) => void;
  }

  let { aliases, loading, ondelete }: Props = $props();
</script>

<section class="rx-card" aria-labelledby="alias-list-heading">
  <h2 id="alias-list-heading">Model Aliases</h2>
  {#if loading}
    <p class="rx-muted">Loading aliases…</p>
  {:else if Object.keys(aliases).length === 0}
    <p class="rx-muted">No aliases configured.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>Alias</th>
            <th>Target Model</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each Object.entries(aliases) as [alias, model]}
            <tr>
              <td class="rx-mono">{alias}</td>
              <td class="rx-mono">{model}</td>
              <td>
                <button class="rx-btn danger small" type="button" onclick={() => ondelete(alias)}>
                  Delete
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>
