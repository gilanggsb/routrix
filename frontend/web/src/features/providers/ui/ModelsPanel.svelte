<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    AlertTriangle,
    AudioLines,
    Binary,
    Brain,
    CheckSquare,
    Download,
    Image,
    MessageSquare,
    Plus,
    Trash2,
    Zap
  } from '@lucide/svelte';
  import type { ComboItem } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import CopyButton from '../../dashboard/components/CopyButton.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import { findModelReferences } from '../../models/logic/models-pure';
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
    ondeleteModels: (aliases: string[], cleanupReferences: boolean) => Promise<boolean>;
    onloadModelReferences: () => Promise<{
      aliases: Record<string, string>;
      combos: ComboItem[];
      error: string;
    }>;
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
    ondeleteModels,
    onloadModelReferences,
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
  let bulkDeleting = $derived(isPending(ui, providerActionKey(card.id, 'delete-models')));

  let families = $derived(modelFamilies(modelRows, modelMeta));
  // A family can vanish with its last model.
  let activeFamily = $derived(families.some((item) => item.family === family) ? family : '');
  let visibleRows = $derived(
    filterModelRows(modelRows, modelMeta, { query, family: activeFamily, capabilities })
  );

  let selecting = $state(false);
  let selectedKeys = $state<string[]>([]);
  let confirmOpen = $state(false);
  let confirmAliases = $state<string[]>([]);
  let cleanupReferences = $state(false);
  let refsLoading = $state(false);
  let refsError = $state('');
  let refAliases = $state<Record<string, string>>({});
  let refCombos = $state<ComboItem[]>([]);
  let refsRequestId = 0;

  let allSelectableRows = $derived(modelRows.filter((row) => row.aliasKey !== null));
  let visibleSelectableRows = $derived(visibleRows.filter((row) => row.aliasKey !== null));
  let visibleSelectedKeys = $derived(
    selectedKeys.filter((key) => visibleSelectableRows.some((row) => row.aliasKey === key))
  );
  let showChecks = $derived(selecting && visibleSelectableRows.length > 0);
  let allVisibleSelected = $derived(
    visibleSelectableRows.length > 0 && visibleSelectedKeys.length === visibleSelectableRows.length
  );
  let partiallySelected = $derived(
    visibleSelectedKeys.length > 0 && visibleSelectedKeys.length < visibleSelectableRows.length
  );
  let affectedRefs = $derived(
    refsError || refsLoading
      ? { aliases: [], combos: [] }
      : findModelReferences(confirmAliases, refAliases, refCombos)
  );
  let hasAffectedRefs = $derived(
    affectedRefs.aliases.length > 0 || affectedRefs.combos.length > 0
  );
  let previewAliases = $derived(confirmAliases.slice(0, 10));
  let extraAliasCount = $derived(Math.max(0, confirmAliases.length - previewAliases.length));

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

  function rowClick(node: HTMLElement, handler: (event: MouseEvent) => void) {
    let current = handler;
    function onClick(event: MouseEvent) {
      current(event);
    }
    node.addEventListener('click', onClick);
    return {
      update(next: (event: MouseEvent) => void) {
        current = next;
      },
      destroy() {
        node.removeEventListener('click', onClick);
      }
    };
  }

  function exitSelection() {
    selecting = false;
    selectedKeys = [];
  }

  function toggleSelectMode() {
    if (selecting) exitSelection();
    else if (allSelectableRows.length > 0 && !locked && run === null) selecting = true;
  }

  function handleRowClick(event: MouseEvent, aliasKey: string | null) {
    if (!aliasKey || locked || run !== null) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest('button, a, input, label')) return;
    selecting = true;
    const next = selectedKeys.includes(aliasKey)
      ? selectedKeys.filter((item) => item !== aliasKey)
      : [...selectedKeys, aliasKey];
    selectedKeys = next;
    if (next.length === 0) selecting = false;
  }

  function togglePickedKey(aliasKey: string, checked: boolean) {
    selectedKeys = checked
      ? selectedKeys.includes(aliasKey)
        ? selectedKeys
        : [...selectedKeys, aliasKey]
      : selectedKeys.filter((item) => item !== aliasKey);
  }

  function toggleSelectAllVisible(checked: boolean) {
    const visibleKeys = visibleSelectableRows
      .map((row) => row.aliasKey)
      .filter((key): key is string => key !== null);
    if (checked) {
      selectedKeys = [...new Set([...selectedKeys, ...visibleKeys])];
    } else {
      const remove = new Set(visibleKeys);
      selectedKeys = selectedKeys.filter((key) => !remove.has(key));
    }
  }

  async function openBulkDeleteModal(keys: string[]) {
    if (keys.length === 0 || locked || run !== null) return;
    confirmAliases = [...keys];
    cleanupReferences = false;
    refsError = '';
    refAliases = {};
    refCombos = [];
    refsLoading = true;
    confirmOpen = true;
    const reqId = ++refsRequestId;
    const result = await onloadModelReferences();
    if (reqId !== refsRequestId || !confirmOpen) return;
    refsLoading = false;
    if (result.error) {
      refsError = result.error;
    } else {
      refAliases = result.aliases;
      refCombos = result.combos;
    }
  }

  function closeBulkDeleteModal() {
    if (bulkDeleting) return;
    confirmOpen = false;
    cleanupReferences = false;
  }

  async function confirmBulkDelete() {
    if (bulkDeleting || confirmAliases.length === 0) return;
    const shouldCleanup = cleanupReferences && !refsError && !refsLoading && hasAffectedRefs;
    const ok = await ondeleteModels(confirmAliases, shouldCleanup);
    if (ok) {
      confirmOpen = false;
      confirmAliases = [];
      cleanupReferences = false;
      exitSelection();
    }
  }

  async function testAll() {
    if (run || !activeConnection) return;
    exitSelection();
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
    exitSelection();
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
          icon={CheckSquare}
          aria-pressed={selecting}
          disabled={allSelectableRows.length === 0 || locked || run !== null}
          onclick={toggleSelectMode}
        >
          {selecting ? 'Done' : 'Select'}
        </Button>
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
          <ul class="models-list" class:is-selecting={showChecks}>
            {#each visibleRows as row (row.fullModel)}
              {@const item = modelMeta[row.fullModel]}
              {@const running = run?.statuses[row.fullModel]}
              {@const status = running ? RUN_STATUS[running] : lastTestStatus(item?.lastTest, Date.now())}
              {@const isTesting = isPending(ui, `test:model:${row.fullModel}`)}
              {@const rowSelected = row.aliasKey !== null && selectedKeys.includes(row.aliasKey)}
              <li
                class="model-row"
                class:is-selectable={row.aliasKey !== null && !locked && run === null}
                class:is-selected={rowSelected}
                data-model-row={row.fullModel}
                use:rowClick={(event) => handleRowClick(event, row.aliasKey)}
              >
                {#if showChecks}
                  {#if row.aliasKey}
                    <input
                      type="checkbox"
                      checked={rowSelected}
                      disabled={locked || run !== null}
                      aria-label={`Select ${row.id}`}
                      onchange={(event) =>
                        row.aliasKey && togglePickedKey(row.aliasKey, event.currentTarget.checked)}
                    />
                  {:else}
                    <span class="model-check-spacer" aria-hidden="true"></span>
                  {/if}
                {/if}
                <div class="model-meta">
                  <span class="model-id">
                    <code class="rx-mono" title={row.fullModel}>{row.id}</code>
                    {#if row.aliasBadge}<span class="rx-badge">alias: {row.aliasBadge}</span>{/if}
                    {#if !row.aliasKey}<span class="rx-badge">Imported</span>{/if}
                    <CopyButton
                      value={row.fullModel}
                      size="sm"
                      title="Copy routed model ID"
                      ariaLabel={`Copy ${row.fullModel}`}
                    />
                  </span>
                  <span class="model-test {status.tone}" title={status.text}>
                    <span class="model-test-text">{status.text}</span>
                  </span>
                </div>
                {@render capabilityChips(item?.capabilities)}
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
                    <span class="model-action-spacer" aria-hidden="true"></span>
                  {/if}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      {#if showChecks && !run}
        <div class="models-foot models-select-foot" role="region" aria-label="Bulk selection actions">
          <div class="models-foot-left">
            <label class="models-select-all">
              <input
                type="checkbox"
                checked={allVisibleSelected}
                indeterminate={partiallySelected}
                disabled={locked || run !== null || visibleSelectableRows.length === 0}
                onchange={(event) => toggleSelectAllVisible(event.currentTarget.checked)}
              />
              <span>Select all ({visibleSelectableRows.length})</span>
            </label>
            <span class="rx-field-hint" role="status">
              {visibleSelectedKeys.length} selected{#if visibleRows.length > visibleSelectableRows.length}
                · {visibleRows.length - visibleSelectableRows.length} Imported excluded{/if}
            </span>
          </div>
          <div class="models-foot-right">
            <Button variant="ghost" size="sm" disabled={bulkDeleting} onclick={exitSelection}>
              Cancel
            </Button>
            <Button
              variant="danger"
              size="sm"
              icon={Trash2}
              loading={bulkDeleting}
              disabled={visibleSelectedKeys.length === 0 || locked || run !== null}
              onclick={() => void openBulkDeleteModal(visibleSelectedKeys)}
            >
              {allVisibleSelected
                ? `Delete All (${visibleSelectedKeys.length})`
                : `Delete ${visibleSelectedKeys.length}`}
            </Button>
          </div>
        </div>
      {/if}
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

  <ModalDialog
    open={confirmOpen}
    title="Remove selected models"
    onclose={closeBulkDeleteModal}
    closeDisabled={bulkDeleting}
  >
    <div class="bulk-delete-modal">
      <p class="bulk-delete-lead">
        Permanently remove
        <strong>{confirmAliases.length} model{confirmAliases.length === 1 ? '' : 's'}</strong>
        from {card.name}?
      </p>

      <ul class="bulk-delete-preview" aria-label="Selected models">
        {#each previewAliases as alias (alias)}
          <li title={alias}>{alias}</li>
        {/each}
        {#if extraAliasCount > 0}
          <li class="bulk-delete-more">and {extraAliasCount} more…</li>
        {/if}
      </ul>

      {#if refsLoading}
        <p class="rx-field-hint" role="status">Checking combo and alias references…</p>
      {:else if !refsError && hasAffectedRefs}
        <div class="bulk-delete-warn" role="note">
          <div class="bulk-delete-warn-head">
            <AlertTriangle size={15} aria-hidden="true" />
            <span>Still referenced by existing combos or aliases</span>
          </div>
          {#if affectedRefs.combos.length > 0}
            <div class="bulk-delete-warn-group">
              <span class="bulk-delete-warn-title">
                Combos ({affectedRefs.combos.length}) — model will be removed from inside combo
              </span>
              <div class="bulk-delete-warn-chips">
                {#each affectedRefs.combos as comboRef (comboRef.id)}
                  <span class="bulk-delete-warn-chip">{comboRef.name}</span>
                {/each}
              </div>
            </div>
          {/if}
          {#if affectedRefs.aliases.length > 0}
            <div class="bulk-delete-warn-group">
              <span class="bulk-delete-warn-title">
                Aliases ({affectedRefs.aliases.length}) — alias entry will be deleted
              </span>
              <div class="bulk-delete-warn-chips">
                {#each affectedRefs.aliases as aliasRef (aliasRef.alias)}
                  <span class="bulk-delete-warn-chip">{aliasRef.alias} → {aliasRef.target}</span>
                {/each}
              </div>
            </div>
          {/if}
          <label class="bulk-delete-cleanup">
            <input
              type="checkbox"
              bind:checked={cleanupReferences}
              disabled={bulkDeleting}
            />
            <span>
              Also delete referencing aliases and remove these models from the combos above
              <small>Combos stay intact even if they become empty. Runs in one atomic transaction.</small>
            </span>
          </label>
        </div>
      {/if}

      <p class="bulk-delete-note">
        <strong>Hard delete:</strong> Selected models and their test metadata are permanently removed
        and cannot be undone. API key restrictions are not changed.
      </p>

      <div class="rx-actions rx-modal-actions">
        <div class="rx-modal-actions-right">
          <Button variant="secondary" disabled={bulkDeleting} onclick={closeBulkDeleteModal}>
            Cancel
          </Button>
          <Button
            variant="danger"
            icon={Trash2}
            loading={bulkDeleting}
            disabled={bulkDeleting || confirmAliases.length === 0}
            onclick={() => void confirmBulkDelete()}
          >
            Remove {confirmAliases.length}
          </Button>
        </div>
      </div>
    </div>
  </ModalDialog>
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
