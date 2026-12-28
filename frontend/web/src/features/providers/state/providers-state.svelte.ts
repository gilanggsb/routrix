import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
import { createActionState, isPending } from '../../dashboard/logic/action-runner';
import {
  addProviderModelAction,
  buildProviderCatalog,
  connectionKey,
  deleteConnectionAction,
  deleteNodeAction,
  deleteProviderModelAction,
  deleteEnvVarAction,
  deleteSelectedConnectionsAction,
  envInUseMessage,
  envVarKey,
  extractProviderModelRows,
  importProviderModelsAction,
  providerActionKey,
  reorderConnectionsAction,
  saveConnectionAction,
  saveEnvVarAction,
  saveNodeAction,
  testAllConnectionsAction,
  testConnectionAction,
  testNodeAction,
  testProviderModelAction,
  toggleConnectionActiveAction,
  toggleProviderActiveAction,
  type ConnectionTestResult,
  type ProviderCardItem,
  type ProviderModelRow,
  type ReauthStep
} from '../logic/providers';
import {
  fetchProviderModelCatalog,
  fetchProvidersAndNodes,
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
  loading = $state(true);
  ui = $state(createActionState());
  showAllApiKey = $state(false);
  /** Last test result per connection id. Kept for this page session only. */
  testResults = $state<Record<string, ConnectionTestResult>>({});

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

  catalog = $derived(buildProviderCatalog(this.connections, this.nodes));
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
    this.modelAliases = modelsResult.aliases;
    this.availableModels = modelsResult.models;
    if (result.error) this.ui.errorMsg = result.error;
    else if (modelsResult.error) this.ui.errorMsg = modelsResult.error;
  };

  refreshModels = async (): Promise<void> => {
    const modelsResult = await fetchProviderModelCatalog();
    this.modelAliases = modelsResult.aliases;
    this.availableModels = modelsResult.models;
    if (modelsResult.error) this.ui.errorMsg = modelsResult.error;
  };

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
        if (editingId) delete this.testResults[editingId];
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
        if (this.editingConn?.id === id) {
          this.closeConnectionModal();
        }
        await this.loadAll();
      },
      name
    );
  };

  deleteSelectedConnections = async (providerId: string, ids: string[]): Promise<void> => {
    await deleteSelectedConnectionsAction(this.ui, providerId, ids, this.loadAll);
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
    this.testResults[id] = { ok: res.ok, message: res.errorMsg };
  };

  testAllConnections = async (
    providerId: string,
    connections: ProviderConnection[]
  ): Promise<void> => {
    await testAllConnectionsAction(this.ui, providerId, connections, (id, result) => {
      this.testResults[id] = result;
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
        this.closeNodeModal();
        await this.loadAll();
      },
      reauthPassword
    );
  };

  testNode = async (id: string, name?: string): Promise<void> => {
    await testNodeAction(this.ui, id, name);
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

  importModels = async (
    providerId: string,
    connId: string,
    prefix: string,
    rows: ProviderModelRow[]
  ): Promise<void> => {
    await importProviderModelsAction(this.ui, providerId, connId, prefix, rows, this.refreshModels);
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

  testModel = (fullModel: string) => {
    return testProviderModelAction(this.ui, fullModel);
  };
}
