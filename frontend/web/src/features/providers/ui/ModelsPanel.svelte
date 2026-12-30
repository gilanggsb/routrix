<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    AudioLines,
    Binary,
    Brain,
    Download,
    Image,
    MessageSquare,
    Plus,
    Trash2,
    Zap
  } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import CopyButton from '../../dashboard/components/CopyButton.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import { isProviderLocked, providerActionKey, type ImportableModel } from '../logic/providers';
  import {
    filterModelRows,
    lastTestStatus,
    MODEL_CAPABILITIES,
    modelCapabilities,
    modelFamilies,
    runModelTests,
    type ModelMetaMap,
    type ProviderCardItem,
    type ProviderModelRow
  } from '../logic/providers-pure';

  interface Props {
    card: ProviderCardItem;
    modelRows: ProviderModelRow[];
    modelMeta: ModelMetaMap;
    ui: ActionState;
    onaddModel: (modelInput: string) => Promise<boolean>;
    ondeleteModel: (aliasKey: string) => void;
    onfetchModels: (
      connectionId: string
    ) => Promise<{ items: ImportableModel[]; total: number } | null>;
    onimportModels: (items: ImportableModel[]) => Promise<void>;
    ontestModel: (fullModel: string) => Promise<'ok' | 'error'>;
    /** One test of a run: no banner, true when it passed. */
    onprobeModel: (fullModel: string) => Promise<boolean>;
    onrefreshModels: () => Promise<void>;
  }

  let {
    card,
    modelRows,
    modelMeta,
    ui,
    onaddModel,
    ondeleteModel,
    onfetchModels,
    onimportModels,
    ontestModel,
    onprobeModel,
    onrefreshModels
  }: Props = $props();

  const ICONS = {
    chat: MessageSquare,
    reasoning: Brain,
    vision: Image,
    audio: AudioLines,
    embedding: Binary
  };

  let query = $state('');
  let family = $state('');
  let capabilities = $state<string[]>([]);
  let adding = $state(false);
  let newModelInput = $state('');

  let activeConnection = $derived(card.connections.find((c) => c.isActive) ?? null);
  // Import and delete lock the provider; a model test only locks its own row.
  let locked = $derived(isProviderLocked(ui, card.id));
  let addPending = $derived(isPending(ui, 'add:model'));
  let importPending = $derived(isPending(ui, providerActionKey(card.id, 'import')));

  let families = $derived(modelFamilies(modelRows, modelMeta));
  // A family can vanish with its last model.
  let activeFamily = $derived(families.some((item) => item.family === family) ? family : '');
  let visibleRows = $derived(
    filterModelRows(modelRows, modelMeta, { query, family: activeFamily, capabilities })
  );

  /** New upstream models that wait for a pick. */
  let importList = $state<{ items: ImportableModel[]; total: number } | null>(null);
  let picked = $state<string[]>([]);
  let importQuery = $state('');
  let shownImports = $derived(
    (importList?.items ?? []).filter((item) =>
      item.modelId.toLowerCase().includes(importQuery.trim().toLowerCase())
    )
  );
  let shownPicked = $derived(shownImports.filter((item) => picked.includes(item.fullModel)).length);

  type RunStatus = 'queued' | 'testing' | 'passed' | 'failed';
  let run = $state<{ total: number; statuses: Record<string, RunStatus> } | null>(null);
  let stopping = $state(false);
  let stopRequested = false;
  onDestroy(() => (stopRequested = true));

  let done = $derived(Object.values(run?.statuses ?? {}));
  let passed = $derived(done.filter((status) => status === 'passed').length);
  let failed = $derived(done.filter((status) => status === 'failed').length);

  const RUN_STATUS: Record<RunStatus, { tone: string; text: string }> = {
    queued: { tone: 'idle', text: 'Queued' },
    testing: { tone: 'run', text: 'Testing' },
    passed: { tone: 'ok', text: 'Passed' },
    failed: { tone: 'err', text: 'Failed' }
  };

  function toggleCapability(id: string) {
    capabilities = capabilities.includes(id)
      ? capabilities.filter((item) => item !== id)
      : [...capabilities, id];
  }

  async function testAll() {
    if (run || !activeConnection) return;
    const models = visibleRows.map((row) => row.fullModel);
    run = {
      total: models.length,
      statuses: Object.fromEntries(models.map((model) => [model, 'queued']))
    };
    stopRequested = false;
    stopping = false;
    await runModelTests(models, {
      test: onprobeModel,
      stopped: () => stopRequested,
      onStart: (model) => {
        if (run) run.statuses[model] = 'testing';
      },
      onResult: (model, ok) => {
        if (run) run.statuses[model] = ok ? 'passed' : 'failed';
      }
    });
    await onrefreshModels();
    run = null;
  }

  function stop() {
    stopRequested = true;
    stopping = true;
  }

  async function openImport() {
    if (!activeConnection) return;
    const found = await onfetchModels(activeConnection.id);
    if (!found?.items.length) return;
    importList = found;
    importQuery = '';
    picked = found.items.map((item) => item.fullModel);
  }

  // Not bind:group, which forgets the picks that the search hides.
  function setPicked(items: ImportableModel[], on: boolean) {
    const names = items.map((item) => item.fullModel);
    const others = picked.filter((name) => !names.includes(name));
    picked = on ? [...others, ...names] : others;
  }

  async function confirmImport() {
    const items = importList?.items.filter((item) => picked.includes(item.fullModel)) ?? [];
    await onimportModels(items);
    importList = null;
  }

  async function handleAddSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!newModelInput.trim() || locked || addPending) return;
    if (await onaddModel(newModelInput)) {
      newModelInput = '';
      adding = false;
    }
  }

  function addFromSearch() {
    newModelInput = query.trim();
    query = '';
    adding = true;
  }
</script>

<section class="provider-section" aria-labelledby="models-heading">
  <div class="section-header">
    <div class="card-header-title">
      <h2 id="models-heading">Models</h2>
      <span class="rx-badge">{modelRows.length}</span>
    </div>
  </div>

  <div class="rx-card models-panel">
    {#if !importList}
      <div class="models-bar">
        <SearchInput bind:value={query} placeholder="Search models" ariaLabel="Search models" />
        <Button
          variant="secondary"
          size="sm"
          icon={Zap}
          loading={run !== null}
          loadingLabel="Testing"
          disabled={!activeConnection || visibleRows.length === 0 || locked}
          onclick={() => void testAll()}
        >
          Test all
        </Button>
        <Button
          variant="secondary"
          size="sm"
          icon={Download}
          loading={importPending}
          disabled={!activeConnection || locked || run !== null}
          onclick={() => void openImport()}
        >
          Import
        </Button>
        <Button
          variant="secondary"
          size="sm"
          icon={Plus}
          aria-expanded={adding}
          onclick={() => (adding = !adding)}
        >
          Add ID
        </Button>
      </div>
    {/if}

    {#if !activeConnection}
      <p class="rx-muted models-note">Add an active connection to test and import models.</p>
    {/if}

    {#if adding && !importList}
      <form class="models-bar add" onsubmit={handleAddSubmit}>
        <div class="rx-field">
          <label for="provider-model-input">Model ID</label>
          <input id="provider-model-input" type="text" class="rx-mono" bind:value={newModelInput} />
        </div>
        <Button
          type="submit"
          size="sm"
          loading={addPending}
          disabled={!newModelInput.trim() || locked}
        >
          Add model
        </Button>
      </form>
    {/if}

    {#if importList}
      <div class="models-bar">
        <div>
          <strong>
            {importList.items.length} new model{importList.items.length === 1 ? '' : 's'} found
          </strong>
          <div class="rx-field-hint">{importList.total} total upstream</div>
        </div>
      </div>
      <div class="models-bar">
        <SearchInput
          bind:value={importQuery}
          placeholder="Search new models"
          ariaLabel="Search new models"
        />
        <label class="models-select-all">
          <input
            type="checkbox"
            checked={shownImports.length > 0 && shownPicked === shownImports.length}
            indeterminate={shownPicked > 0 && shownPicked < shownImports.length}
            disabled={shownImports.length === 0}
            onchange={(event) => setPicked(shownImports, event.currentTarget.checked)}
          />
          Select all
        </label>
        <span class="rx-field-hint" role="status">
          {shownImports.length} of {importList.items.length}
        </span>
      </div>
      {#if shownImports.length === 0}
        <div class="models-empty">
          <p class="rx-muted">No models match</p>
        </div>
      {:else}
        <ul class="models-list import">
          {#each shownImports as item (item.fullModel)}
            <li class="model-row">
              <label class="model-pick">
                <input
                  type="checkbox"
                  checked={picked.includes(item.fullModel)}
                  onchange={(event) => setPicked([item], event.currentTarget.checked)}
                />
                <span class="model-id"><code class="rx-mono">{item.modelId}</code></span>
              </label>
              {@render capabilityChips(item.capabilities)}
            </li>
          {/each}
        </ul>
      {/if}
      <div class="models-foot">
        <span class="rx-field-hint">{picked.length} selected</span>
        <span class="model-actions">
          <Button
            variant="ghost"
            size="sm"
            disabled={importPending}
            onclick={() => (importList = null)}
          >
            Cancel
          </Button>
          <Button
            size="sm"
            loading={importPending}
            disabled={picked.length === 0}
            onclick={() => void confirmImport()}
          >
            Import {picked.length}
          </Button>
        </span>
      </div>
    {:else if modelRows.length === 0}
      <div class="models-empty">
        <p class="rx-muted">No models registered for this provider yet.</p>
        <Button
          size="sm"
          icon={Download}
          loading={importPending}
          disabled={!activeConnection || locked}
          onclick={() => void openImport()}
        >
          Import from /models
        </Button>
      </div>
    {:else}
      <div class="models-body">
        <nav class="models-side" aria-label="Filter models">
          <div class="models-side-inner">
            <span class="models-side-title">Family</span>
            {@render familyButton('', 'All', modelRows.length)}
            {#each families as item (item.family)}
              {@render familyButton(item.family, item.family, item.count)}
            {/each}
            <span class="models-side-title">Can do</span>
            {#each MODEL_CAPABILITIES as item (item.id)}
              {@const Icon = ICONS[item.id]}
              <Button
                unstyled
                class="models-filter"
                aria-pressed={capabilities.includes(item.id)}
                onclick={() => toggleCapability(item.id)}
              >
                <Icon size={14} aria-hidden="true" />
                {item.label}
              </Button>
            {/each}
          </div>
        </nav>

        {#if visibleRows.length === 0}
          <div class="models-empty">
            <p class="rx-muted">No model matches the search and filters.</p>
            {#if query.trim()}
              <Button variant="ghost" size="sm" icon={Plus} onclick={addFromSearch}>
                Add it as a model ID
              </Button>
            {/if}
          </div>
        {:else}
          <ul class="models-list">
            {#each visibleRows as row (row.fullModel)}
              {@const item = modelMeta[row.fullModel]}
              {@const running = run?.statuses[row.fullModel]}
              {@const status = running ? RUN_STATUS[running] : lastTestStatus(item?.lastTest, Date.now())}
              {@const isTesting = isPending(ui, `test:model:${row.fullModel}`)}
              <li class="model-row" data-model-row={row.fullModel}>
                <span class="model-id">
                  <code class="rx-mono" title={row.fullModel}>{row.id}</code>
                  {#if row.aliasBadge}<span class="rx-badge">alias: {row.aliasBadge}</span>{/if}
                  <CopyButton
                    value={row.fullModel}
                    size="sm"
                    title="Copy routed model ID"
                    ariaLabel={`Copy ${row.fullModel}`}
                  />
                </span>
                {@render capabilityChips(item?.capabilities)}
                <span class="model-test {status.tone}">{status.text}</span>
                <span class="model-actions">
                  <Button
                    iconOnly
                    size="sm"
                    icon={Zap}
                    loading={isTesting}
                    label={isTesting ? `Testing ${row.fullModel}` : `Test ${row.fullModel}`}
                    disabled={!activeConnection || run !== null}
                    onclick={() => void ontestModel(row.fullModel)}
                  />
                  {#if row.aliasKey}
                    <Button
                      iconOnly
                      size="sm"
                      icon={Trash2}
                      loading={isPending(ui, `delete:model:${row.aliasKey}`)}
                      label={`Remove ${row.id}`}
                      disabled={locked || run !== null}
                      onclick={() => row.aliasKey && ondeleteModel(row.aliasKey)}
                    />
                  {:else}
                    <span class="rx-badge">Imported</span>
                  {/if}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}

    {#if run}
      <div class="models-progress">
        <progress max={run.total} value={passed + failed} aria-label="Test all progress"></progress>
        <span role="status">
          Testing {passed + failed} of {run.total} · {passed} passed, {failed} failed
        </span>
        <Button variant="ghost" size="sm" disabled={stopping} onclick={stop}>Stop</Button>
      </div>
    {/if}
  </div>
</section>

{#snippet familyButton(value: string, label: string, count: number)}
  <Button
    unstyled
    class="models-filter"
    aria-pressed={activeFamily === value}
    onclick={() => (family = value)}
  >
    {label}
    <small>{count}</small>
  </Button>
{/snippet}

{#snippet capabilityChips(owned: string[] | undefined)}
  <span class="model-caps">
    {#each modelCapabilities(owned) as cap (cap.id)}
      {@const Icon = ICONS[cap.id]}
      <span class="model-cap" title={cap.label}>
        <Icon size={14} aria-hidden="true" />
        <span class="visually-hidden">{cap.label}</span>
      </span>
    {/each}
  </span>
{/snippet}
