<script lang="ts">
  import { onMount } from 'svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import SuccessToast from '../../dashboard/ui/SuccessToast.svelte';
  import { isProxyPoolSaving } from '../logic/proxy-pools';
  import { ProxyPoolsState } from '../state/proxy-pools-state.svelte';
  import ProxyPoolForm from './ProxyPoolForm.svelte';
  import ProxyPoolTable from './ProxyPoolTable.svelte';
  import './ProxyPoolsPage.css';

  const state = new ProxyPoolsState();
  let toastError = $derived(state.ui.errorMsg);

  function dismissError() {
    if (state.ui.errorMsg === toastError) {
      state.ui.errorMsg = '';
    }
  }

  onMount(() => {
    void state.loadPools();
  });
</script>

<div class="proxy-pools-page">
  <SuccessToast message={state.ui.notice} ondismiss={() => (state.ui.notice = '')} />
  <ErrorToast message={toastError} ondismiss={dismissError} />
  <ProxyPoolForm
    editing={state.editing}
    saving={isProxyPoolSaving(state.ui)}
    onsubmitPool={state.save}
    oncancel={state.cancelEdit}
  />
  <ProxyPoolTable
    pools={state.pools}
    loading={state.loading}
    ui={state.ui}
    ontest={state.test}
    onedit={state.startEdit}
    ondelete={(id) => void state.remove(id)}
  />
</div>
