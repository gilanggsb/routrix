<script lang="ts">
  import { onMount } from 'svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { ProxyPoolsState } from '../state/proxy-pools-state.svelte';
  import ProxyPoolForm from './ProxyPoolForm.svelte';
  import ProxyPoolTable from './ProxyPoolTable.svelte';
  import './ProxyPoolsPage.css';

  const state = new ProxyPoolsState();

  onMount(() => {
    void state.loadPools();
  });
</script>

<div class="proxy-pools-page">
  <StatusBanner errorMsg={state.ui.errorMsg} notice={state.ui.notice} />
  <ProxyPoolForm
    editing={state.editing}
    busy={state.ui.busy}
    onsubmitPool={state.save}
    oncancel={state.cancelEdit}
  />
  <ProxyPoolTable
    pools={state.pools}
    loading={state.loading}
    busy={state.ui.busy}
    ontest={state.test}
    onedit={state.startEdit}
    ondelete={(id) => void state.remove(id)}
  />
</div>
