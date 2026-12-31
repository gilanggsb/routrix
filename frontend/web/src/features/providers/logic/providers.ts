import type { ApiCallResult, ProviderConnection } from '../../../lib/api-client';
import {
  formatActionError,
  isPending,
  runApiAction,
  runBatchMutation,
  type ActionState
} from '../../dashboard/logic/action-runner.ts';
import {
  deleteProviderConnection,
  deleteProviderModel,
  deleteProviderModels,
  deleteProviderNode,
  fetchProviderUpstreamModels,
  saveProviderConnection,
  saveProviderModel,
  saveProviderNode,
  testProviderModel,
  validateConnectionDraft,
  validateOutboundTarget,
  validateProviderConnection,
  validateProviderNode,
  type BulkDeleteModelsResult,
  type ProviderConnectionPayload,
  type ProviderNodePayload
} from '../services/providers-api.ts';
import { createEnvVar, deleteEnvVar, updateEnvVar } from '../services/env-api.ts';
import {
  buildConnectionPayload,
  buildDraftConnectionValidationPayload,
  computeReorderedConnectionPriorities,
  connectionDraftFromModel,
  findNewImportedModelIds,
  formatProviderEntityName,
  hasHeaderRef,
  normalizeProviderModelIds,
  parseFetchedCapabilities,
  parseFetchedModelIds,
  type ConnectionDraft,
  type ConnectionHeader,
  type ConnectionTestResult,
  type ProviderModelRow
} from './providers-pure.ts';

export * from './providers-pure.ts';

/** Pending key for one provider action. Any `provider:<id>:…` key locks the whole provider. */
export function providerActionKey(providerId: string, action: string): string {
  return `provider:${providerId}:${action}`;
}

/** Pending key for one connection. `conn:new` stands for a connection that is not saved yet. */
export function connectionKey(connectionId: string | null): string {
  return `conn:${connectionId ?? 'new'}`;
}

/** True while a provider-wide action runs (toggle, reorder, test all, import, bulk delete, node write). */
export function isProviderLocked(ui: ActionState, providerId: string): boolean {
  return isPending(ui, `provider:${providerId}`);
}

/** True when a provider-wide action must wait: the provider is locked or one of its connections is busy. */
export function isProviderBusy(
  ui: ActionState,
  providerId: string,
  connections: ReadonlyArray<{ id: string }>
): boolean {
  return (
    isProviderLocked(ui, providerId) ||
    connections.some((conn) => isPending(ui, connectionKey(conn.id)))
  );
}

/** True when one connection row must wait: its own action or a provider-wide action runs. */
export function isConnectionLocked(ui: ActionState, providerId: string, connectionId: string): boolean {
  return isPending(ui, connectionKey(connectionId)) || isProviderLocked(ui, providerId);
}

/** Validate an outbound provider URL via SSRF protection endpoint. */
export function validateTargetAction(ui: ActionState, rawUrl: string) {
  return runApiAction(ui, 'validate:target', () => validateOutboundTarget(rawUrl.trim()), {
    successNotice: (data) => JSON.stringify(data)
  });
}

/** Probe response; `fallback` is set when the bare base URL failed and `/models` was probed. */
type ProbeResult = { valid: boolean; status: number; fallback?: 'models' | null; baseStatus?: number | null };

type ProbeFn = () => Promise<ApiCallResult<ProbeResult>>;

/** Run a probe and treat `valid === false` as an error rather than success. */
async function probe(probeFn: ProbeFn, label: string): Promise<ApiCallResult<string>> {
  const res = await probeFn();
  if (!res.ok) return res;
  const via =
    res.data.fallback === 'models'
      ? ` via /models fallback (base URL returned HTTP ${res.data.baseStatus})`
      : '';
  if (res.data.valid) {
    return { ok: true, status: res.status, data: `${label} verified${via} (HTTP ${res.data.status}).` };
  }
  return { ok: false, status: 200, error: `${label} check failed${via} (HTTP ${res.data.status}).` };
}

function runProbeAction(ui: ActionState, key: string, probeFn: ProbeFn, label: string) {
  return runApiAction(ui, key, () => probe(probeFn, label), {
    successNotice: (message) => message
  });
}

/** Probe a saved provider connection using its stored URL and decrypted credentials. */
export function testConnectionAction(ui: ActionState, connectionId: string, connectionName?: string) {
  const label = formatProviderEntityName(connectionId, connectionName);
  return runProbeAction(
    ui,
    connectionKey(connectionId),
    () => validateProviderConnection(connectionId),
    `Connection "${label}"`
  );
}

/** Probe a connection draft directly from the Add/Edit modal before or after saving. */
export async function testConnectionDraftAction(
  ui: ActionState,
  editing: ProviderConnection | null,
  draft: Pick<ConnectionDraft, 'baseUrl'> & Partial<Pick<ConnectionDraft, 'name' | 'headers'>>,
  secretApiKey: string,
  reauthPassword = ''
): Promise<ReauthStep | null> {
  const payload = buildDraftConnectionValidationPayload(editing, draft, secretApiKey);
  if (!payload.connectionId && !payload.baseUrl) {
    ui.errorMsg = 'Upstream Base URL is required to test connection.';
    ui.notice = '';
    return null;
  }

  const trimmedName = draft.name?.trim() || editing?.name?.trim();
  const label = trimmedName ? `Connection "${trimmedName}"` : 'Connection';
  const run = () => probe(() => validateConnectionDraft(payload, reauthPassword), label);
  return runReauthAction(ui, 'test:draft', reauthPassword, HEADER_REAUTH_REASON, run, {
    successNotice: (message) => message
  });
}

/** Probe a saved provider node URL using SSRF-guarded validation. */
export function testNodeAction(ui: ActionState, nodeId: string, nodeName?: string) {
  const label = formatProviderEntityName(nodeId, nodeName);
  return runProbeAction(
    ui,
    providerActionKey(nodeId, 'test-node'),
    () => validateProviderNode(nodeId),
    `Node "${label}"`
  );
}

/** The dashboard password step of a write. `error` is empty until a retry fails. */
export interface ReauthStep {
  reason: string;
  error: string;
}

const SAVE_REAUTH_REASON =
  'This change sends a saved API key to a new address. Confirm your dashboard password.';
const HEADER_REAUTH_REASON =
  'This connection sends a saved secret in a header. Confirm your dashboard password.';
const DELETE_REAUTH_REASON =
  'Deleting this node sends a saved API key to a new address. Confirm your dashboard password.';

/**
 * Run a write that the server may gate with the dashboard password. Returns the password step
 * to show, or null when none is needed. Errors of the step stay out of the page banner.
 */
async function runReauthAction<T>(
  ui: ActionState,
  key: string,
  reauthPassword: string,
  reason: string,
  run: () => Promise<ApiCallResult<T>>,
  options: Parameters<typeof runApiAction<T>>[3]
): Promise<ReauthStep | null> {
  let step = null as ReauthStep | null;
  await runApiAction(ui, key, run, {
    ...options,
    formatError: (result) => {
      if (result.status === 403 && result.error === 'reauth_required') {
        step = { reason, error: '' };
      } else if (reauthPassword && result.status !== 200) {
        step = {
          reason,
          error:
            result.status === 401
              ? 'The password was not accepted. Nothing was changed.'
              : formatActionError(result)
        };
      } else {
        return formatActionError(result);
      }
      return '';
    }
  });
  return step;
}

/** Save a new or edited provider connection and refresh state on success. */
export function saveConnectionAction(
  ui: ActionState,
  editingId: string | null,
  payload: ProviderConnectionPayload,
  onSuccess: () => Promise<void>,
  reauthPassword = ''
) {
  const run = () => saveProviderConnection(editingId, payload, reauthPassword);
  const headers = (payload.data?.headers ?? []) as ConnectionHeader[];
  const reason = headers.some((header) => hasHeaderRef(header.value))
    ? HEADER_REAUTH_REASON
    : SAVE_REAUTH_REASON;
  return runReauthAction(ui, connectionKey(editingId), reauthPassword, reason, run, {
    successNotice: (data) => {
      const label = formatProviderEntityName(data.connection.id, data.connection.name);
      return editingId
        ? `Updated provider connection "${label}".`
        : `Created provider connection "${label}".`;
    },
    onSuccess
  });
}

/** Toggle active state on a single provider connection without altering stored credentials. */
export function toggleConnectionActiveAction(
  ui: ActionState,
  connection: ProviderConnection,
  isActive: boolean,
  onSuccess: () => Promise<void>
) {
  const payload = buildConnectionPayload({ ...connectionDraftFromModel(connection), isActive }, '');
  const label = formatProviderEntityName(connection.id, connection.name);
  return runApiAction(ui, connectionKey(connection.id), () => saveProviderConnection(connection.id, payload), {
    successNotice: `${isActive ? 'Enabled' : 'Disabled'} connection "${label}".`,
    onSuccess
  });
}

/** Toggle active state for all connections belonging to a provider card. */
export async function toggleProviderActiveAction(
  ui: ActionState,
  providerId: string,
  connections: ReadonlyArray<ProviderConnection>,
  isActive: boolean,
  onSuccess: () => Promise<void>
) {
  const byId = new Map(connections.map((conn) => [conn.id, conn]));
  await runBatchMutation(
    ui,
    connections.map((conn) => conn.id),
    (id) => {
      const conn = byId.get(id) as ProviderConnection;
      return saveProviderConnection(
        id,
        buildConnectionPayload({ ...connectionDraftFromModel(conn), isActive }, '')
      );
    },
    {
      key: providerActionKey(providerId, 'toggle'),
      successNotice: (count) =>
        `${isActive ? 'Enabled' : 'Disabled'} ${count} connection${count === 1 ? '' : 's'}.`,
      onDone: onSuccess
    }
  );
}

/** Delete a provider connection and refresh state on success. */
export function deleteConnectionAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>,
  connectionName?: string
) {
  const label = formatProviderEntityName(id, connectionName);
  return runApiAction(ui, connectionKey(id), () => deleteProviderConnection(id), {
    successNotice: `Deleted provider connection "${label}".`,
    onSuccess
  });
}

/** Move a provider connection up or down by updating sequential priorities. */
export async function reorderConnectionsAction(
  ui: ActionState,
  providerId: string,
  connections: ReadonlyArray<ProviderConnection>,
  connectionId: string,
  direction: 'up' | 'down',
  onSuccess: () => Promise<void>
) {
  const updates = computeReorderedConnectionPriorities(connections, connectionId, direction);
  const byId = new Map(updates.map((update) => [update.connection.id, update]));
  await runBatchMutation(
    ui,
    updates.map(({ connection }) => connection.id),
    (id) => {
      const { connection, priority } = byId.get(id) as (typeof updates)[number];
      return saveProviderConnection(
        id,
        buildConnectionPayload({ ...connectionDraftFromModel(connection), priority }, '')
      );
    },
    {
      key: providerActionKey(providerId, 'reorder'),
      successNotice: () => 'Updated connection priority order.',
      onDone: onSuccess
    }
  );
}

/** Save a new or edited provider node and refresh state on success. */
export function saveNodeAction(
  ui: ActionState,
  editingId: string | null,
  payload: ProviderNodePayload,
  onSuccess: () => Promise<void>,
  reauthPassword = ''
) {
  const run = () => saveProviderNode(editingId, payload, reauthPassword);
  const key = editingId ? providerActionKey(editingId, 'save-node') : 'node:new';
  return runReauthAction(ui, key, reauthPassword, SAVE_REAUTH_REASON, run, {
    successNotice: (data) => {
      const label = formatProviderEntityName(data.node.id, data.node.name);
      return editingId
        ? `Updated provider node "${label}".`
        : `Created provider node "${label}".`;
    },
    onSuccess
  });
}

/** Delete a provider node and refresh state on success. */
export function deleteNodeAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>,
  nodeName?: string,
  reauthPassword = ''
) {
  const label = formatProviderEntityName(id, nodeName);
  const run = () => deleteProviderNode(id, reauthPassword);
  return runReauthAction(ui, providerActionKey(id, 'delete-node'), reauthPassword, DELETE_REAUTH_REASON, run, {
    successNotice: `Deleted provider node "${label}".`,
    onSuccess
  });
}

const ENV_REAUTH_REASON =
  'Environment variables hold secrets. Confirm your dashboard password.';

/** Pending key for one environment variable. `env:new` stands for one that is not saved yet. */
export function envVarKey(name: string | null): string {
  return `env:${name ?? 'new'}`;
}

/** Create a variable, or set a new value when `editingName` is set. */
export function saveEnvVarAction(
  ui: ActionState,
  editingName: string | null,
  name: string,
  value: string,
  onSuccess: () => Promise<void>,
  reauthPassword = ''
) {
  const run = () =>
    editingName
      ? updateEnvVar(editingName, value, reauthPassword)
      : createEnvVar(name, value, reauthPassword);
  return runReauthAction(ui, envVarKey(editingName), reauthPassword, ENV_REAUTH_REASON, run, {
    successNotice: editingName ? `Updated variable "${editingName}".` : `Created variable "${name}".`,
    onSuccess
  });
}

/** Delete a variable. `inUse` is true when the server refuses because a connection refers to it. */
export async function deleteEnvVarAction(
  ui: ActionState,
  name: string,
  onSuccess: () => Promise<void>,
  reauthPassword = ''
): Promise<{ step: ReauthStep | null; inUse: boolean }> {
  let inUse = false;
  const run = async () => {
    const res = await deleteEnvVar(name, reauthPassword);
    inUse = !res.ok && res.status === 409;
    return res;
  };
  const step = await runReauthAction(ui, envVarKey(name), reauthPassword, ENV_REAUTH_REASON, run, {
    successNotice: `Deleted variable "${name}".`,
    onSuccess
  });
  if (!inUse) return { step, inUse };
  ui.errorMsg = '';
  return { step: null, inUse };
}

/** Probe all connections for a provider one-by-one and summarize pass/fail count. */
export async function testAllConnectionsAction(
  ui: ActionState,
  providerId: string,
  connections: ReadonlyArray<ProviderConnection>,
  onResult?: (id: string, result: ConnectionTestResult) => void
) {
  const activeConns = connections.filter((c) => c.isActive);
  if (activeConns.length === 0) {
    ui.errorMsg = 'No active connections to test.';
    ui.notice = '';
    return;
  }
  await runApiAction(
    ui,
    providerActionKey(providerId, 'test-all'),
    async (): Promise<ApiCallResult<string>> => {
      let passed = 0;
      const failedLabels: string[] = [];
      for (const conn of activeConns) {
        const res = await validateProviderConnection(conn.id);
        const ok = res.ok && res.data.valid;
        onResult?.(conn.id, {
          ok,
          message: res.ok ? `Check failed (HTTP ${res.data.status}).` : formatActionError(res)
        });
        if (ok) {
          passed += 1;
        } else {
          failedLabels.push(formatProviderEntityName(conn.id, conn.name));
        }
      }
      const failed = activeConns.length - passed;
      if (failed === 0) {
        return {
          ok: true,
          status: 200,
          data: `All ${activeConns.length} active connection${activeConns.length === 1 ? '' : 's'} passed.`
        };
      }
      return {
        ok: false,
        status: 200,
        error: `${passed}/${activeConns.length} connections passed (${failed} failed: ${failedLabels.join(', ')}).`
      };
    },
    { successNotice: (message) => message }
  );
}

/** Save a manual model under `<prefix>/<modelId>` and refresh model state. */
export async function addProviderModelAction(
  ui: ActionState,
  prefix: string,
  rawModelInput: string,
  existingRows: ReadonlyArray<ProviderModelRow>,
  onSuccess: () => Promise<void>
): Promise<boolean> {
  const { modelId, fullModel } = normalizeProviderModelIds(prefix, rawModelInput);
  if (!modelId) {
    ui.errorMsg = 'Model ID is required.';
    ui.notice = '';
    return false;
  }
  if (
    existingRows.some(
      (row) =>
        row.id.toLowerCase() === modelId.toLowerCase() ||
        row.fullModel.toLowerCase() === fullModel.toLowerCase()
    )
  ) {
    ui.errorMsg = `Model "${modelId}" already exists for this provider.`;
    ui.notice = '';
    return false;
  }
  const res = await runApiAction(ui, `add:model:${fullModel}`, () => saveProviderModel(fullModel), {
    successNotice: `Added model "${fullModel}".`,
    onSuccess
  });
  return res.ok;
}

/** Delete a provider model entry by its alias key and refresh model state. */
export function deleteProviderModelAction(
  ui: ActionState,
  aliasKey: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, `delete:model:${aliasKey}`, () => deleteProviderModel(aliasKey), {
    successNotice: `Removed model "${aliasKey}".`,
    onSuccess
  });
}

function formatBulkDeleteNotice(data: BulkDeleteModelsResult): string {
  const base = `Removed ${data.deletedCount} model${data.deletedCount === 1 ? '' : 's'}.`;
  const cleaned: string[] = [];
  if (data.removedAliases.length > 0) {
    cleaned.push(`${data.removedAliases.length} alias${data.removedAliases.length === 1 ? '' : 'es'}`);
  }
  if (data.updatedCombos.length > 0) {
    cleaned.push(`${data.updatedCombos.length} combo${data.updatedCombos.length === 1 ? '' : 's'}`);
  }
  return cleaned.length > 0 ? `${base} Cleaned up ${cleaned.join(' and ')}.` : base;
}

/** Permanently delete multiple provider model aliases in one request and refresh model state. */
export async function deleteProviderModelsAction(
  ui: ActionState,
  providerId: string,
  aliases: ReadonlyArray<string>,
  cleanupReferences: boolean,
  onSuccess: () => Promise<void>
): Promise<boolean> {
  if (aliases.length === 0) return false;
  const res = await runApiAction(
    ui,
    providerActionKey(providerId, 'delete-models'),
    () => deleteProviderModels(aliases, cleanupReferences),
    {
      successNotice: (data) => formatBulkDeleteNotice(data),
      onSuccess
    }
  );
  return res.ok;
}

/** An upstream model the provider does not have yet. */
export interface ImportableModel {
  modelId: string;
  fullModel: string;
  capabilities: string[] | undefined;
}

/** Fetch upstream `/models` and keep the new ones. Null when the fetch failed. */
export async function fetchImportableModelsAction(
  ui: ActionState,
  providerId: string,
  connectionId: string,
  prefix: string,
  existingRows: ReadonlyArray<ProviderModelRow>
): Promise<{ items: ImportableModel[]; total: number } | null> {
  const res = await runApiAction(
    ui,
    providerActionKey(providerId, 'import'),
    async (): Promise<ApiCallResult<{ items: ImportableModel[]; total: number }>> => {
      const res = await fetchProviderUpstreamModels(connectionId);
      if (!res.ok) {
        if (res.status === 404 || res.status === 405 || res.status === 501) {
          return {
            ok: false,
            status: 200,
            error: 'Upstream /models import is not enabled on this server yet. Add models manually.'
          };
        }
        return res;
      }
      const fetchedIds = parseFetchedModelIds(res.data);
      const capabilities = parseFetchedCapabilities(res.data);
      const byFullModel = new Map(
        fetchedIds.map((id) => [
          normalizeProviderModelIds(prefix, id).fullModel,
          capabilities.get(id.toLowerCase())
        ])
      );
      const items = findNewImportedModelIds(existingRows, fetchedIds, prefix).map((item) => ({
        ...item,
        capabilities: byFullModel.get(item.fullModel)
      }));
      return { ok: true, status: 200, data: { items, total: fetchedIds.length } };
    },
    {
      successNotice: ({ items, total }) => {
        if (total === 0) return 'Upstream /models returned no models.';
        return items.length === 0 ? 'All upstream models are already added.' : '';
      }
    }
  );
  return res.ok ? (res.data ?? null) : null;
}

/** Register the picked upstream models. */
export async function importProviderModelsAction(
  ui: ActionState,
  providerId: string,
  items: ReadonlyArray<ImportableModel>,
  onSuccess: () => Promise<void>
) {
  return runApiAction(
    ui,
    providerActionKey(providerId, 'import'),
    async (): Promise<ApiCallResult<string>> => {
      let imported = 0;
      let failure = '';
      for (const item of items) {
        const saveRes = await saveProviderModel(item.fullModel, item.capabilities);
        if (!saveRes.ok) {
          failure = formatActionError(saveRes);
          break;
        }
        imported += 1;
      }
      if (imported > 0) await onSuccess();
      if (failure) return { ok: false, status: 200, error: failure };
      return {
        ok: true,
        status: 200,
        data: `Imported ${imported} model${imported === 1 ? '' : 's'} from /models.`
      };
    },
    { successNotice: (message) => message }
  );
}

/** Run a lightweight chat completion probe for a single routed model ID. */
export async function testProviderModelAction(
  ui: ActionState,
  fullModel: string
): Promise<'ok' | 'error'> {
  const res = await runApiAction(ui, `test:model:${fullModel}`, () => testProviderModel(fullModel), {
    successNotice: `Model "${fullModel}" responded successfully.`
  });
  return res.ok ? 'ok' : 'error';
}
