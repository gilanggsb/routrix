import type { ComboItem, ProviderConnection, ProviderNode } from '../../../lib/api-client';
import { createActionState, isPending } from '../../dashboard/logic/action-runner';
import { fetchModelsAndCombos } from '../../models/services/models-api';
import {
  addProviderModelAction,
  buildProviderCatalog,
  connectionKey,
  deleteConnectionAction,
  deleteNodeAction,
  deleteProviderModelAction,
  deleteProviderModelsAction,
  deleteEnvVarAction,
  envInUseMessage,
  envVarKey,
  extractProviderModelRows,
  fetchImportableModelsAction,
  importProviderModelsAction,
  latestStoredTest,
  providerActionKey,
  reorderConnectionsAction,
  saveConnectionAction,
  saveEnvVarAction,
  saveNodeAction,
  storedConnectionTests,
  testAllConnectionsAction,
  testConnectionAction,
  testNodeAction,
  testProviderModelAction,
  toggleConnectionActiveAction,
  toggleProviderActiveAction,
  type ConnectionTestResult,
  type ImportableModel,
  type ModelMeta,
  type ProviderCardItem,
  type ProviderModelRow,
  type ReauthStep
} from '../logic/providers';
import {
  fetchProviderModelCatalog,
  fetchProvidersAndNodes,
  saveProviderPrefix,
  testProviderModel,
  type ProviderConnectionPayload,
  type ProviderNodePayload
} from '../services/providers-api';
import { fetchEnvVars, type EnvVar } from '../services/env-api';

/** Reactive state and orchestration for provider connections, custom nodes, and model aliases. */
export class ProvidersState {
  connections = $state<ProviderConnection[]>([]);
  nodes = $state<ProviderNode[]>([]);
  modelAliases = $state<Record<string, string>>({});
  availableModels = $state<string[]>([]);
  modelMeta = $state<Record<string, ModelMeta>>({});
  providerPrefixes = $state<Record<string, string>>({});
  loading = $state(true);
  ui = $state(createActionState());
  showAllApiKey = $state(false);
  /** Tests run on this page, per connection id. They win over the stored ones. */
  private sessionResults = $state<Record<string, ConnectionTestResult>>({});
  /** Latest node or connection test run on this page, per provider id. */
  private sessionProviderTests = $state<Record<string, ConnectionTestResult>>({});
  testResults = $derived<Record<string, ConnectionTestResult>>({
    ...storedConnectionTests(this.connections),
    ...this.sessionResults
  });

  providerTestFor(card: ProviderCardItem): ConnectionTestResult | undefined {
    return this.sessionProviderTests[card.id] ?? latestStoredTest(card);
  }

  /** A settings change makes the old result of the provider stale. */
  private forgetProviderTest(connectionId: string | null, providerId?: string): void {
    const id = providerId ?? this.connections.find((conn) => conn.id === connectionId)?.provider;
    if (id) delete this.sessionProviderTests[id];
  }

  toggleShowAllApiKey = (): void => {
    this.showAllApiKey = !this.showAllApiKey;
  };

  showConnectionModal = $state(false);
  /** The add drawer picks a provider first. Editing shows the details only. */
  connectionStep = $state<'pick' | 'details'>('details');
  editingConn = $state<ProviderConnection | null>(null);
  connectionDefaultProvider = $state<string | undefined>(undefined);
  connectionDefaultBaseUrl = $state<string | undefined>(undefined);

  showNodeModal = $state(false);
  editingNode = $state<ProviderNode | null>(null);
  defaultNodeType = $state<'openai-compatible' | 'anthropic-compatible'>('openai-compatible');

  envVars = $state<EnvVar[]>([]);
  envLoading = $state(true);
  envLoadError = $state('');
  /** Why the last delete was refused. */
  envInUseMsg = $state('');
  /** The open variable form. `name` is null for a new variable. */
  envForm = $state<{ name: string | null } | null>(null);
  /** A variable delete that waits for the dashboard password. */
  envDelete = $state<{ name: string; step: ReauthStep } | null>(null);
  /** The open form shows the action error; the page banner sits behind the modal. */
  formOpen = $derived(this.showConnectionModal || this.showNodeModal || this.envForm !== null);

  envSaving = $derived(
    this.envForm !== null && isPending(this.ui, envVarKey(this.envForm.name))
  );
  envDeleting = $derived(
    this.envDelete !== null && isPending(this.ui, envVarKey(this.envDelete.name))
  );

  /** A node delete that waits for the dashboard password. */
  nodeDelete = $state<{ id: string; name?: string; onDeleted?: () => void; step: ReauthStep } | null>(
    null
  );

  /** The open connection form is saving. Locks the dialog close. */
  connectionSaving = $derived(
    isPending(this.ui, connectionKey(this.editingConn?.id ?? null))
  );

  /** The open node form is saving. Locks the dialog close. */
  nodeSaving = $derived(
    this.editingNode
      ? isPending(this.ui, providerActionKey(this.editingNode.id, 'save-node'))
      : isPending(this.ui, 'node:new')
  );

  /** The password step of a node delete is running. Locks the dialog close. */
  nodeDeleting = $derived(
    this.nodeDelete !== null &&
      isPending(this.ui, providerActionKey(this.nodeDelete.id, 'delete-node'))
  );

  catalog = $derived(
    buildProviderCatalog(this.connections, this.nodes, this.providerPrefixes)
  );
  allCards = $derived([...this.catalog.customCards, ...this.catalog.builtinCards]);
  providerFormOptions = $derived(
    this.allCards.map((card) => ({
      id: card.id,
      label: card.kind === 'custom' ? `${card.name} (${card.subtitle})` : card.name,
      defaultBaseUrl: card.defaultBaseUrl
    }))
  );

  findCard(providerId: string | null): ProviderCardItem | null {
    return providerId ? (this.allCards.find((card) => card.id === providerId) ?? null) : null;
  }

  modelRowsFor(card: ProviderCardItem): ProviderModelRow[] {
    return extractProviderModelRows(card, this.modelAliases, this.availableModels);
  }

  loadAll = async (): Promise<void> => {
    this.loading = true;
    const [result, modelsResult] = await Promise.all([
      fetchProvidersAndNodes(),
      fetchProviderModelCatalog()
    ]);
    this.loading = false;
    this.connections = result.connections;
    this.nodes = result.nodes;
    this.applyModels(modelsResult);
    if (result.error) this.ui.errorMsg = result.error;
    else if (modelsResult.error) this.ui.errorMsg = modelsResult.error;
  };

  refreshModels = async (): Promise<void> => {
    const modelsResult = await fetchProviderModelCatalog();
    // A failed reload keeps the list on screen.
    if (modelsResult.error) this.ui.errorMsg = modelsResult.error;
    else this.applyModels(modelsResult);
  };

  private applyModels(result: Awaited<ReturnType<typeof fetchProviderModelCatalog>>): void {
    this.modelAliases = result.aliases;
    this.availableModels = result.models;
    this.modelMeta = result.meta;
    this.providerPrefixes = result.prefixes;
  }

  openAddConnectionModal = (card?: ProviderCardItem | null): void => {
    this.editingConn = null;
    this.connectionDefaultProvider = card?.id;
    this.connectionDefaultBaseUrl = card?.defaultBaseUrl;
    this.connectionStep = card ? 'details' : 'pick';
    this.ui.errorMsg = '';
    this.showConnectionModal = true;
    void this.loadEnvVars();
  };

  openEditConnectionModal = (conn: ProviderConnection): void => {
    this.editingConn = conn;
    this.connectionDefaultProvider = conn.provider;
    this.connectionDefaultBaseUrl = undefined;
    this.connectionStep = 'details';
    this.ui.errorMsg = '';
    this.showConnectionModal = true;
    void this.loadEnvVars();
  };

  pickConnectionProvider = (card: ProviderCardItem): void => {
    this.connectionDefaultProvider = card.id;
    this.connectionDefaultBaseUrl = card.defaultBaseUrl;
    this.connectionStep = 'details';
  };

  backToProviderPick = (): void => {
    this.ui.errorMsg = '';
    this.connectionStep = 'pick';
  };

  closeConnectionModal = (): void => {
    this.ui.errorMsg = '';
    this.showConnectionModal = false;
    this.editingConn = null;
  };

  openAddNodeModal = (nodeType: 'openai-compatible' | 'anthropic-compatible'): void => {
    this.editingNode = null;
    this.defaultNodeType = nodeType;
    this.ui.errorMsg = '';
    this.showNodeModal = true;
  };

  openEditNodeModal = (node: ProviderNode): void => {
    this.editingNode = node;
    this.defaultNodeType =
      node.type === 'anthropic-compatible' ? 'anthropic-compatible' : 'openai-compatible';
    this.ui.errorMsg = '';
    this.showNodeModal = true;
  };

  closeNodeModal = (): void => {
    this.ui.errorMsg = '';
    this.showNodeModal = false;
    this.editingNode = null;
  };

  saveConnection = (
    payload: ProviderConnectionPayload,
    reauthPassword: string
  ): Promise<ReauthStep | null> => {
    const editingId = this.editingConn?.id ?? null;
    return saveConnectionAction(
      this.ui,
      editingId,
      payload,
      async () => {
        // The old test result does not describe the new settings.
        if (editingId) delete this.sessionResults[editingId];
        this.forgetProviderTest(editingId, payload.provider);
        this.closeConnectionModal();
        await this.loadAll();
      },
      reauthPassword
    );
  };

  deleteConnection = async (id: string, name?: string): Promise<void> => {
    await deleteConnectionAction(
      this.ui,
      id,
      async () => {
        this.forgetProviderTest(id);
        if (this.editingConn?.id === id) {
          this.closeConnectionModal();
        }
        await this.loadAll();
      },
      name
    );
  };

  reorderConnection = async (
    providerId: string,
    connections: ProviderConnection[],
    id: string,
    dir: 'up' | 'down'
  ): Promise<void> => {
    await reorderConnectionsAction(this.ui, providerId, connections, id, dir, this.loadAll);
  };

  testConnection = async (id: string, name?: string): Promise<void> => {
    const res = await testConnectionAction(this.ui, id, name);
    const result = { ok: res.ok, message: res.errorMsg, testedAt: new Date().toISOString() };
    this.sessionResults[id] = result;
    const providerId = this.connections.find((conn) => conn.id === id)?.provider;
    if (providerId) this.sessionProviderTests[providerId] = result;
  };

  testAllConnections = async (
    providerId: string,
    connections: ProviderConnection[]
  ): Promise<void> => {
    // One failure makes the whole run failed.
    let failed: ConnectionTestResult | undefined;
    await testAllConnectionsAction(this.ui, providerId, connections, (id, run) => {
      const result = { ...run, testedAt: new Date().toISOString() };
      this.sessionResults[id] = result;
      if (!result.ok) failed ??= result;
      this.sessionProviderTests[providerId] = failed ?? result;
    });
  };

  toggleConnectionActive = async (conn: ProviderConnection, next: boolean): Promise<void> => {
    await toggleConnectionActiveAction(this.ui, conn, next, this.loadAll);
  };

  toggleProviderActive = async (card: ProviderCardItem, next: boolean): Promise<void> => {
    await toggleProviderActiveAction(this.ui, card.id, card.connections, next, this.loadAll);
  };

  saveNode = (payload: ProviderNodePayload, reauthPassword: string): Promise<ReauthStep | null> => {
    return saveNodeAction(
      this.ui,
      this.editingNode?.id ?? null,
      payload,
      async () => {
        if (this.editingNode) delete this.sessionProviderTests[this.editingNode.id];
        this.closeNodeModal();
        await this.loadAll();
      },
      reauthPassword
    );
  };

  testNode = async (id: string, name?: string): Promise<void> => {
    const res = await testNodeAction(this.ui, id, name);
    this.sessionProviderTests[id] = {
      ok: res.ok,
      message: res.errorMsg,
      testedAt: new Date().toISOString()
    };
  };

  deleteNode = async (
    id: string,
    name?: string,
    onDeleted?: () => void,
    reauthPassword = ''
  ): Promise<void> => {
    const step = await deleteNodeAction(
      this.ui,
      id,
      async () => {
        if (this.editingNode?.id === id) {
          this.closeNodeModal();
        }
        await this.loadAll();
        onDeleted?.();
      },
      name,
      reauthPassword
    );
    this.nodeDelete = step ? { id, name, onDeleted, step } : null;
  };

  confirmNodeDelete = async (reauthPassword: string): Promise<void> => {
    const pending = this.nodeDelete;
    if (!pending) return;
    await this.deleteNode(pending.id, pending.name, pending.onDeleted, reauthPassword);
  };

  cancelNodeDelete = (): void => {
    if (!this.nodeDeleting) this.nodeDelete = null;
  };

  addModel = (prefix: string, modelInput: string, rows: ProviderModelRow[]) => {
    return addProviderModelAction(this.ui, prefix, modelInput, rows, this.refreshModels);
  };

  deleteModel = async (aliasKey: string): Promise<void> => {
    await deleteProviderModelAction(this.ui, aliasKey, this.refreshModels);
  };

  deleteModels = (
    providerId: string,
    aliases: ReadonlyArray<string>,
    cleanupReferences = false
  ): Promise<boolean> => {
    return deleteProviderModelsAction(
      this.ui,
      providerId,
      aliases,
      cleanupReferences,
      this.refreshModels
    );
  };

  loadModelReferences = async (): Promise<{
    aliases: Record<string, string>;
    combos: ComboItem[];
    error: string;
  }> => {
    const result = await fetchModelsAndCombos();
    return { aliases: result.aliases, combos: result.combos, error: result.error };
  };

  fetchImportable = (
    providerId: string,
    connId: string,
    prefix: string,
    rows: ProviderModelRow[]
  ) => fetchImportableModelsAction(this.ui, providerId, connId, prefix, rows);

  importModels = async (providerId: string, items: ImportableModel[]): Promise<void> => {
    await importProviderModelsAction(this.ui, providerId, items, this.refreshModels);
  };

  /** A test without banners, for a run over many models. */
  probeModel = async (fullModel: string): Promise<boolean> => (await testProviderModel(fullModel)).ok;

  /** Returns why the prefix was refused, or '' when it is saved. */
  savePrefix = async (providerId: string, prefix: string): Promise<string> => {
    const res = await saveProviderPrefix(providerId, prefix);
    if (!res.ok) {
      return res.status === 400
        ? 'Use letters, digits, dot, dash or underscore, starting with a letter or digit.'
        : res.error;
    }
    await this.loadAll();
    this.ui.notice = `Model prefix is now "${res.data.prefix}/".`;
    return '';
  };

  loadEnvVars = async (): Promise<void> => {
    this.envLoading = true;
    const res = await fetchEnvVars();
    this.envLoading = false;
    if (res.ok) this.envVars = res.data;
    this.envLoadError = res.ok ? '' : res.error;
  };

  openEnvForm = (name: string | null): void => {
    this.ui.errorMsg = '';
    this.envInUseMsg = '';
    this.envForm = { name };
  };

  closeEnvForm = (): void => {
    this.ui.errorMsg = '';
    this.envForm = null;
  };

  saveEnvVar = (name: string, value: string, reauthPassword: string): Promise<ReauthStep | null> => {
    return saveEnvVarAction(
      this.ui,
      this.envForm?.name ?? null,
      name,
      value,
      async () => {
        this.closeEnvForm();
        await this.loadEnvVars();
      },
      reauthPassword
    );
  };

  deleteEnvVar = async (name: string, reauthPassword = ''): Promise<void> => {
    this.envInUseMsg = '';
    const { step, inUse } = await deleteEnvVarAction(
      this.ui,
      name,
      this.loadEnvVars,
      reauthPassword
    );
    this.envDelete = step ? { name, step } : null;
    if (inUse) {
      // The list may be older than the reference that blocks the delete.
      await this.loadEnvVars();
      const usedBy = this.envVars.find((item) => item.name === name)?.usedBy ?? [];
      this.envInUseMsg = envInUseMessage(name, usedBy);
    }
  };

  confirmEnvDelete = async (reauthPassword: string): Promise<void> => {
    if (this.envDelete) await this.deleteEnvVar(this.envDelete.name, reauthPassword);
  };

  cancelEnvDelete = (): void => {
    if (!this.envDeleting) this.envDelete = null;
  };

  testModel = async (fullModel: string) => {
    const outcome = await testProviderModelAction(this.ui, fullModel);
    // The server stored the result; read it back.
    const notice = this.ui.notice;
    const errorMsg = this.ui.errorMsg;
    await this.refreshModels();
    this.ui.notice = notice;
    this.ui.errorMsg = errorMsg || this.ui.errorMsg;
    return outcome;
  };
}
