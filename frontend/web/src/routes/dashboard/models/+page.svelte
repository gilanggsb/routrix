<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import { apiRequest, formatApiError, type ComboItem } from '../../../lib/api-client';
  import './models.css';

  let aliases: Record<string, string> = $state({});
  let combos: ComboItem[] = $state([]);
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  let aliasName = $state('');
  let aliasTarget = $state('openai/gpt-4o');

  let editingComboId: string | null = $state(null);
  let comboId = $state('');
  let comboName = $state('');
  let comboKind = $state('fallback');
  let comboModelsText = $state('openai/gpt-4o, claude/claude-sonnet-4-20250514');

  async function loadAll() {
    loading = true;
    const [modelRes, comboRes] = await Promise.all([
      apiRequest<{ aliases: Record<string, string>; models: string[] }>('/api/models'),
      apiRequest<{ combos: ComboItem[] }>('/api/combos')
    ]);
    loading = false;
    if (modelRes.ok) aliases = modelRes.data.aliases;
    else errorMsg = formatApiError(modelRes);

    if (comboRes.ok) combos = comboRes.data.combos;
    else if (!errorMsg) errorMsg = formatApiError(comboRes);
  }

  onMount(() => {
    void loadAll();
  });

  async function submitAlias(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await apiRequest<{ alias: string; model: string }>('/api/models', {
      method: 'PUT',
      body: { alias: aliasName.trim(), model: aliasTarget.trim() }
    });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Mapped alias "${res.data.alias}" -> "${res.data.model}".`;
    aliasName = '';
    await loadAll();
  }

  async function removeAlias(alias: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await apiRequest('/api/models/alias', {
      method: 'DELETE',
      body: { alias }
    });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted alias "${alias}".`;
    await loadAll();
  }

  function resetComboForm() {
    editingComboId = null;
    comboId = '';
    comboName = '';
    comboKind = 'fallback';
    comboModelsText = 'openai/gpt-4o';
  }

  function editCombo(item: ComboItem) {
    editingComboId = item.id;
    comboId = item.id;
    comboName = item.name;
    comboKind = item.kind;
    comboModelsText = item.models.map((m) => (typeof m === 'string' ? m : JSON.stringify(m))).join(', ');
  }

  async function submitCombo(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    errorMsg = '';
    notice = '';

    const models = comboModelsText
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    const payload = {
      id: comboId.trim(),
      name: comboName.trim(),
      kind: comboKind,
      models
    };

    const res = editingComboId
      ? await apiRequest<{ combo: ComboItem }>(
          `/api/combos/${encodeURIComponent(editingComboId)}`,
          { method: 'PUT', body: payload }
        )
      : await apiRequest<{ combo: ComboItem }>('/api/combos', {
          method: 'POST',
          body: payload
        });

    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingComboId
      ? `Updated combo "${res.data.combo.name}".`
      : `Created combo "${res.data.combo.name}".`;
    resetComboForm();
    await loadAll();
  }

  async function removeCombo(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await apiRequest(`/api/combos/${encodeURIComponent(id)}`, { method: 'DELETE' });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted combo "${id}".`;
    if (editingComboId === id) resetComboForm();
    await loadAll();
  }
</script>

<svelte:head>
  <title>Models &amp; Combos | Routrix</title>
</svelte:head>

<DashboardShell
  title="Models, Aliases &amp; Combos"
  subtitle="Configure deterministic model aliases (T0.10 alias-to-model mapping) and ordered fallback combos."
>
  <div class="models-page">
    {#if errorMsg}
      <div class="rx-banner error" role="alert">{errorMsg}</div>
    {/if}
    {#if notice}
      <div class="rx-banner success" role="status">{notice}</div>
    {/if}

    <div class="rx-grid cols-2">
      <section class="rx-card" aria-labelledby="alias-form-heading">
        <h2 id="alias-form-heading">Set Model Alias (T0.10 Fixed Order)</h2>
        <form class="rx-form-grid" onsubmit={submitAlias}>
          <div class="rx-field">
            <label for="alias-name">Alias Name</label>
            <input id="alias-name" type="text" bind:value={aliasName} placeholder="fast" required />
          </div>
          <div class="rx-field">
            <label for="alias-target">Target Model</label>
            <input id="alias-target" type="text" bind:value={aliasTarget} required />
          </div>
          <div class="rx-actions span-all">
            <button class="rx-btn" type="submit" disabled={busy}>Save Alias</button>
          </div>
        </form>
      </section>

      <section class="rx-card" aria-labelledby="combo-form-heading">
        <h2 id="combo-form-heading">{editingComboId ? `Edit Combo (${editingComboId})` : 'Add Combo'}</h2>
        <form class="rx-form-grid" onsubmit={submitCombo}>
          <div class="rx-field">
            <label for="combo-id">Combo ID</label>
            <input id="combo-id" type="text" bind:value={comboId} disabled={editingComboId !== null} required />
          </div>
          <div class="rx-field">
            <label for="combo-name">Combo Name (Model ID)</label>
            <input id="combo-name" type="text" bind:value={comboName} placeholder="smart-default" required />
          </div>
          <div class="rx-field">
            <label for="combo-kind">Strategy</label>
            <select id="combo-kind" bind:value={comboKind}>
              <option value="fallback">fallback</option>
              <option value="round-robin">round-robin</option>
            </select>
          </div>
          <div class="rx-field span-all">
            <label for="combo-models">Models (comma-separated in priority order)</label>
            <input id="combo-models" type="text" bind:value={comboModelsText} required />
          </div>
          <div class="rx-actions span-all">
            <button class="rx-btn" type="submit" disabled={busy}>
              {editingComboId ? 'Save Combo' : 'Create Combo'}
            </button>
            {#if editingComboId}
              <button class="rx-btn secondary" type="button" onclick={resetComboForm}>Cancel</button>
            {/if}
          </div>
        </form>
      </section>
    </div>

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
                    <button class="rx-btn danger small" type="button" onclick={() => removeAlias(alias)}>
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
                      <button class="rx-btn secondary small" type="button" onclick={() => editCombo(item)}>
                        Edit
                      </button>
                      <button class="rx-btn danger small" type="button" onclick={() => removeCombo(item.id)}>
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
  </div>
</DashboardShell>
