import {
  apiRequest,
  type ApiKeyMeta,
  type ProviderConnection,
  type ProviderNode
} from '../../../lib/api-client.ts';
import { API_ROUTES } from '../../../lib/routes.ts';
import {
  authenticatedMutation,
  confirmSessionDenied,
  type getSession
} from '../../auth/services/auth-api.ts';
import { fetchModelsAndCombos } from '../../models/services/models-api.ts';
import {
  collectPlaygroundModelOptions,
  collectSelectableModels,
  extractChatResponse,
  extractSseDelta,
  parseSseEvents,
  type ChatCompletionRequest,
  type ChatUsageSummary,
  type SelectableModelOption
} from './chat-pure.ts';

export * from './chat-pure.ts';

export type GatewayChatOutcome =
  | {
      kind: 'ok';
      status: number;
      content: string;
      model: string | null;
      usage: ChatUsageSummary | null;
    }
  | {
      kind: 'error';
      status: number;
      error: string;
    }
  | {
      kind: 'signed-out';
    };

/** Load aliases, combos, and provider-scoped models for the `/dashboard/chat` selector. */
export async function loadChatModels(): Promise<{
  options: SelectableModelOption[];
  error: string;
}> {
  const [{ aliases, combos, models, customModels, error }, connRes, nodeRes] = await Promise.all([
    fetchModelsAndCombos(),
    apiRequest<{ connections: ProviderConnection[] }>(API_ROUTES.providers),
    apiRequest<{ nodes: ProviderNode[] }>(API_ROUTES.providerNodes)
  ]);
  const connections = connRes.ok && Array.isArray(connRes.data.connections) ? connRes.data.connections : [];
  const nodes = nodeRes.ok && Array.isArray(nodeRes.data.nodes) ? nodeRes.data.nodes : [];
  return {
    options: collectPlaygroundModelOptions({
      aliases,
      combos,
      models,
      customModels,
      connections,
      nodes
    }),
    error
  };
}

/** Load active API keys for optional key-scoped routing tests in `/dashboard/chat`. */
export async function loadChatApiKeys(): Promise<ApiKeyMeta[]> {
  const res = await apiRequest<{ apiKeys: ApiKeyMeta[] }>(API_ROUTES.keys);
  if (!res.ok || !Array.isArray(res.data.apiKeys)) return [];
  return res.data.apiKeys.filter((k) => k.isActive);
}

function parseNonStreamError(status: number, rawText: string): GatewayChatOutcome {
  let parsed: unknown = null;
  if (rawText.trim()) {
    try {
      parsed = JSON.parse(rawText);
    } catch {
      parsed = null;
    }
  }
  const extracted = extractChatResponse(parsed);
  const fallback =
    rawText.trim() && parsed === null
      ? rawText.trim()
      : `Gateway request failed (${status}).`;
  return {
    kind: 'error',
    status,
    error: extracted.ok
      ? fallback
      : extracted.error === 'Empty or unrecognized gateway response.'
        ? fallback
        : extracted.error
  };
}

export interface GatewayChatDeps {
  mutate?: typeof authenticatedMutation;
  checkSession?: typeof getSession;
  redirect?: (url: string) => void;
}

/** Send an OpenAI-compatible chat completion request (non-streaming or SSE streaming). */
export async function sendGatewayChatAction(
  payload: ChatCompletionRequest,
  onDelta?: (delta: { content: string; model: string | null; usage: ChatUsageSummary | null }) => void,
  deps: GatewayChatDeps = {}
): Promise<GatewayChatOutcome> {
  const mutate = deps.mutate ?? authenticatedMutation;
  const result = await mutate(API_ROUTES.dashboardChatCompletions, 'POST', payload);
  if (result.kind === 'denied' || (result.kind === 'response' && result.response.status === 401)) {
    if (await confirmSessionDenied(deps.checkSession, deps.redirect)) {
      return { kind: 'signed-out' };
    }
    if (result.kind === 'response') {
      const rawText = await result.response.text().catch(() => '');
      return parseNonStreamError(401, rawText);
    }
    return { kind: 'error', status: 401, error: 'Authentication required.' };
  }
  if (result.kind === 'password-change-required') {
    return { kind: 'error', status: 403, error: 'Change the default password to continue.' };
  }
  if (result.kind !== 'response') {
    return { kind: 'error', status: 503, error: 'Gateway server is unavailable.' };
  }

  const contentType = result.response.headers.get('content-type')?.toLowerCase() ?? '';
  if (result.response.ok && payload.stream && contentType.includes('text/event-stream') && result.response.body) {
    const reader = result.response.body.getReader();
    const decoder = new TextDecoder();
    let buffer = '';
    let content = '';
    let model: string | null = null;
    let usage: ChatUsageSummary | null = null;

    while (true) {
      const { value, done } = await reader.read();
      if (value) {
        buffer += decoder.decode(value, { stream: !done });
        const { events, remainder } = parseSseEvents(buffer);
        buffer = remainder;
        for (const ev of events) {
          const parsed = extractSseDelta(ev);
          if (parsed.model) model = parsed.model;
          if (parsed.usage) usage = parsed.usage;
          if (parsed.error) {
            await reader.cancel().catch(() => {});
            return { kind: 'error', status: 502, error: parsed.error };
          }
          if (parsed.contentDelta) {
            content += parsed.contentDelta;
            onDelta?.({ content, model, usage });
          }
          if (parsed.done) {
            await reader.cancel().catch(() => {});
            return { kind: 'ok', status: result.response.status, content, model, usage };
          }
        }
      }
      if (done) {
        if (buffer.trim()) {
          const { events } = parseSseEvents(`${buffer}\n\n`);
          for (const ev of events) {
            const parsed = extractSseDelta(ev);
            if (parsed.model) model = parsed.model;
            if (parsed.usage) usage = parsed.usage;
            if (parsed.error) return { kind: 'error', status: 502, error: parsed.error };
            if (parsed.contentDelta) {
              content += parsed.contentDelta;
              onDelta?.({ content, model, usage });
            }
          }
        }
        break;
      }
    }

    return { kind: 'ok', status: result.response.status, content, model, usage };
  }

  const rawText = await result.response.text().catch(() => '');
  if (!result.response.ok) {
    return parseNonStreamError(result.response.status, rawText);
  }

  let parsed: unknown = null;
  if (rawText.trim()) {
    try {
      parsed = JSON.parse(rawText);
    } catch {
      parsed = null;
    }
  }
  const extracted = extractChatResponse(parsed);
  if (!extracted.ok) {
    return {
      kind: 'error',
      status: result.response.status,
      error: extracted.error
    };
  }

  return {
    kind: 'ok',
    status: result.response.status,
    content: extracted.content,
    model: extracted.model,
    usage: extracted.usage
  };
}
