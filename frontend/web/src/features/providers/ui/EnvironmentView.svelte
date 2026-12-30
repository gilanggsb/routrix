<script lang="ts">
  import { onMount } from 'svelte';
  import { Pencil, Plus, Trash2 } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { formatRelativeAge } from '../../usage/logic/topology';
  import { envVarKey } from '../logic/providers';
  import { envViewState } from '../logic/providers-pure';
  import type { EnvVar } from '../services/env-api';

  interface Props {
    vars: EnvVar[];
    loading: boolean;
    loadError: string;
    inUseMsg: string;
    ui: ActionState;
    onload: () => void;
    onadd: () => void;
    onedit: (name: string) => void;
    ondelete: (name: string) => void;
  }

  let { vars, loading, loadError, inUseMsg, ui, onload, onadd, onedit, ondelete }: Props = $props();

  let view = $derived(envViewState(loading, loadError, vars.length));

  onMount(() => onload());
</script>

<p class="rx-muted env-intro">
  Encrypted values for secret headers. Saved values cannot be viewed, only replaced.
</p>

<StatusBanner errorMsg={inUseMsg} />

{#if view === 'loading'}
  <section class="rx-card">
    <p class="rx-muted" role="status">Loading variables…</p>
  </section>
{:else if view === 'error'}
  <section class="rx-card empty-connections">
    <StatusBanner errorMsg={loadError} />
    <Button size="sm" variant="secondary" onclick={onload}>Retry</Button>
  </section>
{:else if view === 'empty'}
  <section class="rx-card empty-connections">
    <p class="empty-title">No variables yet</p>
    <p class="rx-muted">Save a token once here. Then pick it in any connection's secret header.</p>
    <Button size="sm" icon={Plus} onclick={onadd}>Add variable</Button>
  </section>
{:else}
  <StatusBanner errorMsg={loadError} />
  <section class="rx-card">
    <div class="card-header-bar compact">
      <h2 class="detail-card-title">Environment variables</h2>
      <Button size="sm" icon={Plus} onclick={onadd}>Add variable</Button>
    </div>
    <ul class="conn-list env-list">
      {#each vars as item (item.name)}
        {@const busy = isPending(ui, envVarKey(item.name))}
        <li class="conn-row">
          <div class="conn-row-info">
            <div class="conn-row-title">
              <strong class="env-name">{item.name}</strong>
              <span class="rx-badge">
                {item.usedBy.length ? `Used by ${item.usedBy.length}` : 'Not used'}
              </span>
            </div>
            <div class="conn-row-sub rx-muted">
              {#if item.usedBy.length}
                <span>{item.usedBy.map((user) => user.name).join(', ')}</span>
                <span aria-hidden="true">·</span>
              {/if}
              <span title={item.updatedAt}>Updated {formatRelativeAge(item.updatedAt)}</span>
            </div>
          </div>
          <div class="conn-row-actions">
            <Button
              size="sm"
              variant="secondary"
              icon={Pencil}
              aria-label={`Edit ${item.name}`}
              disabled={busy}
              onclick={() => onedit(item.name)}
            >
              Edit
            </Button>
            <Button
              size="sm"
              variant="danger"
              icon={Trash2}
              aria-label={`Delete ${item.name}`}
              loading={busy}
              onclick={() => ondelete(item.name)}
            >
              Delete
            </Button>
          </div>
        </li>
      {/each}
    </ul>
  </section>
{/if}
