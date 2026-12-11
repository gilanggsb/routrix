import type { ProviderConnection } from '../../../lib/api-client';
import { formatActionError, runApiAction, type ActionState } from '../../dashboard/logic/action-runner';
import {
  deleteProviderConnection,
  deleteProviderModel,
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
  type ProviderConnectionPayload,
  type ProviderNodePayload
} from '../services/providers-api';
import {
  appendModelsPathIfEligible,
  buildConnectionPayload,
  buildDraftConnectionValidationPayload,
  computeReorderedConnectionPriorities,
  connectionDraftFromModel,
  findNewImportedModelIds,
  normalizeProviderModelIds,
  parseFetchedModelIds,
  type ConnectionDraft,
  type ProviderModelRow
} from './providers-pure';

export * from './providers-pure';

/** Validate an outbound provider URL via SSRF protection endpoint. */
export function validateTargetAction(ui: ActionState, rawUrl: string) {
  return runApiAction(ui, () => validateOutboundTarget(rawUrl.trim()), {
    successNotice: (data) => JSON.stringify(data)
  });
}

/** Run a probe action and treat `valid === false` as an error rather than success. */
async function runProbeAction(
  ui: ActionState,
  probeFn: () => Promise<{ ok: true; status: number; data: { valid: boolean; status: number } } | { ok: false; status: number; error: string }>,
  label: string
) {
  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  try {
    const res = await probeFn();
    if (!res.ok) {
      ui.errorMsg = formatActionError(res);
      return res;
    }
    if (res.data.valid) {
      ui.notice = `${label} verified (HTTP ${res.data.status}).`;
    } else {
      ui.errorMsg = `${label} check failed (HTTP ${res.data.status}).`;
    }
    return res;
  } finally {
    ui.busy = false;
  }
}

/** Probe a saved provider connection using its stored URL and decrypted credentials. */
export function testConnectionAction(ui: ActionState, connectionId: string) {
  return runProbeAction(ui, () => validateProviderConnection(connectionId), `Connection "${connectionId}"`);
}

/** Probe a connection draft directly from the Add/Edit modal before or after saving. */
export async function testConnectionDraftAction(
  ui: ActionState,
  editing: ProviderConnection | null,
  draft: Pick<ConnectionDraft, 'baseUrl'>,
  secretApiKey: string
) {
  const payload = buildDraftConnectionValidationPayload(editing, draft, secretApiKey);
  if (!payload.connectionId && !payload.baseUrl) {
    ui.errorMsg = 'Upstream Base URL is required to test connection.';
    ui.notice = '';
    return { ok: false as const, status: 400, error: ui.errorMsg };
  }

  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  try {
    const res = await validateConnectionDraft(payload);
    if (!res.ok) {
      ui.errorMsg = formatActionError(res);
      return res;
    }
    if (res.data.valid) {
      ui.notice = `Connection verified (HTTP ${res.data.status}).`;
      return res;
    }
    if (res.data.status === 404 && payload.baseUrl) {
      const modelsUrl = appendModelsPathIfEligible(payload.baseUrl);
      if (modelsUrl) {
        const modelsRes = await validateConnectionDraft({
          baseUrl: modelsUrl,
          ...(payload.apiKey ? { apiKey: payload.apiKey } : {})
        });
        if (modelsRes.ok && modelsRes.data.valid) {
          ui.notice = `Connection verified via /models (HTTP ${modelsRes.data.status}).`;
          return modelsRes;
        }
        if (modelsRes.ok) {
          ui.errorMsg = `Connection check failed (HTTP ${modelsRes.data.status}).`;
          return modelsRes;
        }
      }
    }
    ui.errorMsg = `Connection check failed (HTTP ${res.data.status}).`;
    return res;
  } finally {
    ui.busy = false;
  }
}

/** Probe a saved provider node URL using SSRF-guarded validation. */
export function testNodeAction(ui: ActionState, nodeId: string) {
  return runProbeAction(ui, () => validateProviderNode(nodeId), `Node "${nodeId}"`);
}

/** Save a new or edited provider connection and refresh state on success. */
export function saveConnectionAction(
  ui: ActionState,
  editingId: string | null,
  payload: ProviderConnectionPayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => saveProviderConnection(editingId, payload), {
    successNotice: (data) =>
      editingId
        ? `Updated provider connection "${data.connection.id}".`
        : `Created provider connection "${data.connection.id}".`,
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
  return runApiAction(ui, () => saveProviderConnection(connection.id, payload), {
    successNotice: `${isActive ? 'Enabled' : 'Disabled'} connection "${connection.id}".`,
    onSuccess
  });
}

/** Toggle active state for all connections belonging to a provider card. */
export async function toggleProviderActiveAction(
  ui: ActionState,
  connections: ReadonlyArray<ProviderConnection>,
  isActive: boolean,
  onSuccess: () => Promise<void>
) {
  if (connections.length === 0) return;
  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  try {
    const results = await Promise.all(
      connections.map((conn) =>
        saveProviderConnection(
          conn.id,
          buildConnectionPayload({ ...connectionDraftFromModel(conn), isActive }, '')
        )
      )
    );
    const failed = results.find((res) => !res.ok);
    if (failed && !failed.ok) {
      ui.errorMsg = failed.error;
      return;
    }
    ui.notice = `${isActive ? 'Enabled' : 'Disabled'} ${connections.length} connection${connections.length === 1 ? '' : 's'}.`;
    await onSuccess();
  } finally {
    ui.busy = false;
  }
}

/** Delete a provider connection and refresh state on success. */
export function deleteConnectionAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => deleteProviderConnection(id), {
    successNotice: `Deleted provider connection "${id}".`,
    onSuccess
  });
}

/** Delete multiple selected provider connections and refresh state on success. */
export async function deleteSelectedConnectionsAction(
  ui: ActionState,
  ids: ReadonlyArray<string>,
  onSuccess: () => Promise<void>
) {
  if (ids.length === 0) return;
  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  try {
    const results = await Promise.all(ids.map((id) => deleteProviderConnection(id)));
    const failed = results.find((res) => !res.ok);
    if (failed && !failed.ok) {
      ui.errorMsg = failed.error;
      await onSuccess();
      return;
    }
    ui.notice = `Deleted ${ids.length} connection${ids.length === 1 ? '' : 's'}.`;
    await onSuccess();
  } finally {
    ui.busy = false;
  }
}

/** Move a provider connection up or down by updating sequential priorities. */
export async function reorderConnectionsAction(
  ui: ActionState,
  connections: ReadonlyArray<ProviderConnection>,
  connectionId: string,
  direction: 'up' | 'down',
  onSuccess: () => Promise<void>
) {
  const updates = computeReorderedConnectionPriorities(connections, connectionId, direction);
  if (updates.length === 0) return;

  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  try {
    const results = await Promise.all(
      updates.map(({ connection, priority }) =>
        saveProviderConnection(
          connection.id,
          buildConnectionPayload({ ...connectionDraftFromModel(connection), priority }, '')
        )
      )
    );
    const failed = results.find((res) => !res.ok);
    if (failed && !failed.ok) {
      ui.errorMsg = failed.error;
      return;
    }
    ui.notice = 'Updated connection priority order.';
    await onSuccess();
  } finally {
    ui.busy = false;
  }
}

/** Save a new or edited provider node and refresh state on success. */
export function saveNodeAction(
  ui: ActionState,
  editingId: string | null,
  payload: ProviderNodePayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => saveProviderNode(editingId, payload), {
    successNotice: (data) =>
      editingId
        ? `Updated provider node "${data.node.id}".`
        : `Created provider node "${data.node.id}".`,
    onSuccess
  });
}

/** Delete a provider node and refresh state on success. */
export function deleteNodeAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => deleteProviderNode(id), {
    successNotice: `Deleted provider node "${id}".`,
    onSuccess
  });
}

/** Probe all connections for a provider one-by-one and summarize pass/fail count. */
export async function testAllConnectionsAction(
  ui: ActionState,
  connections: ReadonlyArray<ProviderConnection>
) {
  const activeConns = connections.filter((c) => c.isActive);
  if (activeConns.length === 0) {
    ui.errorMsg = 'No active connections to test.';
    ui.notice = '';
    return;
  }
  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  let passed = 0;
  try {
    for (const conn of activeConns) {
      const res = await validateProviderConnection(conn.id);
      if (res.ok && res.data.valid) passed += 1;
    }
    const failed = activeConns.length - passed;
    if (failed === 0) {
      ui.notice = `All ${activeConns.length} active connection${activeConns.length === 1 ? '' : 's'} passed.`;
    } else {
      ui.errorMsg = `${passed}/${activeConns.length} connections passed (${failed} failed).`;
    }
  } finally {
    ui.busy = false;
  }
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
  const res = await runApiAction(ui, () => saveProviderModel(fullModel), {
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
  return runApiAction(ui, () => deleteProviderModel(aliasKey), {
    successNotice: `Removed model "${aliasKey}".`,
    onSuccess
  });
}

/** Fetch upstream `/models` via backend endpoint and register any new models. */
export async function importProviderModelsAction(
  ui: ActionState,
  connectionId: string,
  prefix: string,
  existingRows: ReadonlyArray<ProviderModelRow>,
  onSuccess: () => Promise<void>
) {
  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  try {
    const res = await fetchProviderUpstreamModels(connectionId);
    if (!res.ok) {
      if (res.status === 404 || res.status === 405 || res.status === 501) {
        ui.errorMsg =
          'Upstream /models import is not enabled on this server yet. Add models manually below.';
      } else {
        ui.errorMsg = formatActionError(res);
      }
      return;
    }

    const fetchedIds = parseFetchedModelIds(res.data);
    if (fetchedIds.length === 0) {
      ui.notice = 'Upstream /models returned no models.';
      return;
    }

    const additions = findNewImportedModelIds(existingRows, fetchedIds, prefix);
    if (additions.length === 0) {
      ui.notice = 'All upstream models are already added.';
      return;
    }

    let imported = 0;
    for (const item of additions) {
      const saveRes = await saveProviderModel(item.fullModel);
      if (!saveRes.ok) {
        ui.errorMsg = formatActionError(saveRes);
        break;
      }
      imported += 1;
    }
    if (imported > 0) {
      ui.notice = `Imported ${imported} model${imported === 1 ? '' : 's'} from /models.`;
      await onSuccess();
    }
  } finally {
    ui.busy = false;
  }
}

/** Run a lightweight chat completion probe for a single routed model ID. */
export async function testProviderModelAction(
  ui: ActionState,
  fullModel: string
): Promise<'ok' | 'error'> {
  const res = await testProviderModel(fullModel);
  if (res.ok) {
    ui.errorMsg = '';
    ui.notice = `Model "${fullModel}" responded successfully.`;
    return 'ok';
  }
  ui.notice = '';
  ui.errorMsg = formatActionError(res);
  return 'error';
}
