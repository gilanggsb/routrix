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
  extractRoutrixEvent,
  extractRoutrixMeta,
  extractSseDelta,
  parseSseEvents,
  type ChatApproval,
  type ChatCompletionRequest,
  type ChatUsageMeta,
  type ChatUsageSummary,
  type SelectableModelOption,
  type UsageToolRun
} from './chat-pure.ts';

export * from './chat-pure.ts';

export type GatewayChatOutcome =
  | {
      kind: 'ok';
      status: number;
      content: string;
      reasoning?: string;
      model: string | null;
      usage: ChatUsageSummary | null;
      meta?: ChatUsageMeta;
    }
  | {
      kind: 'error';
      status: number;
      error: string;
      code?: string;
      /** Text received before a stream failed. */
      partial?: { content: string; reasoning: string };
    }
  /** The user stopped the request before any text arrived. */
  | { kind: 'stopped' }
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

/** Which opt-ins for the Playground tools are on. Any failure reads as off. */
export async function loadChatToolAccess(): Promise<{ usage: boolean; privacy: boolean }> {
  const res = await apiRequest<Record<string, unknown>>(API_ROUTES.settings);
  return {
    usage: res.ok && res.data.chatUsageAccess === true,
    privacy: res.ok && res.data.chatPrivacyAccess === true
  };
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
  /** Aborts the request when the user stops it. */
  signal?: AbortSignal;
}

const INTERRUPTED = 'The response stream was interrupted before it finished.';
/** The gateway can report an accounting failure after `[DONE]`; wait this long for it. */
const AFTER_DONE_TIMEOUT_MS = 2000;

export interface ChatStreamDelta {
  content: string;
  reasoning?: string;
  model: string | null;
  usage: ChatUsageSummary | null;
  /** Usage tool runs, aliases, and notices seen so far. */
  meta?: ChatUsageMeta;
}

const UNSUPPORTED_NOTICE = 'This model does not support tools, so it answered without them.';

function readWithin(
  reader: ReadableStreamDefaultReader<Uint8Array>,
  timeoutMs: number
): Promise<ReadableStreamReadResult<Uint8Array>> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<ReadableStreamReadResult<Uint8Array>>((resolve) => {
    timer = setTimeout(() => resolve({ done: true, value: undefined }), timeoutMs);
  });
  return Promise.race([reader.read(), timeout]).finally(() => clearTimeout(timer));
}

/** Consume an OpenAI SSE body. A failed stream keeps the text received so far. */
async function readChatStream(
  body: ReadableStream<Uint8Array>,
  status: number,
  onDelta?: (delta: ChatStreamDelta) => void,
  signal?: AbortSignal
): Promise<GatewayChatOutcome> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';
  let content = '';
  let reasoning = '';
  let model: string | null = null;
  let usage: ChatUsageSummary | null = null;
  let finished = false;
  let sawDone = false;
  const tools: UsageToolRun[] = [];
  const aliases: [string, string][] = [];
  const notices: string[] = [];
  let approval: ChatApproval | undefined;
  const currentMeta = (): ChatUsageMeta => ({
    ...(tools.length ? { tools: [...tools] } : {}),
    ...(aliases.length ? { aliases: [...aliases] } : {}),
    ...(notices.length ? { notices: [...notices] } : {}),
    ...(approval ? { approval } : {})
  });

  const metaField = (): { meta?: ChatUsageMeta } => {
    const meta = currentMeta();
    return Object.keys(meta).length ? { meta } : {};
  };

  const succeed = (): GatewayChatOutcome => ({
    kind: 'ok',
    status,
    content,
    ...(reasoning ? { reasoning } : {}),
    model,
    usage,
    ...metaField()
  });
  const fail = (errorStatus: number, error: string, code?: string): GatewayChatOutcome => ({
    kind: 'error',
    status: errorStatus,
    error,
    ...(code ? { code } : {}),
    ...(content || reasoning ? { partial: { content, reasoning } } : {})
  });

  while (true) {
    let chunk: ReadableStreamReadResult<Uint8Array>;
    try {
      chunk = await (sawDone ? readWithin(reader, AFTER_DONE_TIMEOUT_MS) : reader.read());
    } catch (error) {
      // A user stop is not a failure.
      if (signal?.aborted && !content && !reasoning) return { kind: 'stopped' };
      if (finished || (error instanceof Error && error.name === 'AbortError')) return succeed();
      return fail(502, INTERRUPTED);
    }

    buffer += decoder.decode(chunk.value, { stream: !chunk.done });
    // At EOF, close the last event so it is parsed too.
    const { events, remainder } = parseSseEvents(chunk.done ? `${buffer}\n\n` : buffer);
    buffer = remainder;

    for (const event of events) {
      const routrix = extractRoutrixEvent(event);
      if (routrix) {
        if (routrix.type === 'tool') {
          const running = tools.findIndex((t) => t.name === routrix.name && t.status === 'running');
          const { type: _type, ...run } = routrix;
          if (running >= 0) tools[running] = run;
          else tools.push(run);
        } else if (routrix.type === 'aliases') {
          aliases.push(...routrix.entries);
        } else if (routrix.type === 'approval') {
          const { type: _type, ...asked } = routrix;
          approval = asked;
        } else if (!notices.includes(routrix.text)) {
          notices.push(routrix.text);
        }
        onDelta?.({ content, ...(reasoning ? { reasoning } : {}), model, usage, ...metaField() });
        continue;
      }
      const parsed = extractSseDelta(event);
      if (parsed.model) model = parsed.model;
      if (parsed.usage) usage = parsed.usage;
      if (parsed.error) {
        await reader.cancel().catch(() => {});
        return fail(parsed.errorCode === 'idle_timeout' ? 504 : 502, parsed.error, parsed.errorCode);
      }
      if (parsed.done) sawDone = finished = true;
      if (sawDone) continue;
      if (parsed.finished) finished = true;
      const answer = parsed.contentDelta + (parsed.refusalDelta ?? '');
      if (answer || parsed.reasoningDelta) {
        content += answer;
        reasoning += parsed.reasoningDelta ?? '';
        onDelta?.({ content, ...(reasoning ? { reasoning } : {}), model, usage, ...metaField() });
      }
    }

    if (chunk.done) break;
  }

  await reader.cancel().catch(() => {});
  return finished ? succeed() : fail(502, INTERRUPTED);
}

/** Send an OpenAI-compatible chat completion request (non-streaming or SSE streaming). */
export async function sendGatewayChatAction(
  payload: ChatCompletionRequest,
  onDelta?: (delta: ChatStreamDelta) => void,
  deps: GatewayChatDeps = {}
): Promise<GatewayChatOutcome> {
  const mutate = deps.mutate ?? authenticatedMutation;
  const result = await mutate(API_ROUTES.dashboardChatCompletions, 'POST', payload, undefined, deps.signal);
  if (deps.signal?.aborted) return { kind: 'stopped' };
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
    return { kind: 'error', status: 403, error: 'Change your password to continue.' };
  }
  if (result.kind !== 'response') {
    return { kind: 'error', status: 503, error: 'Gateway server is unavailable.' };
  }

  const contentType = result.response.headers.get('content-type')?.toLowerCase() ?? '';
  const unsupported = result.response.headers.get('x-routrix-usage-tools') === 'unsupported';
  if (result.response.ok && payload.stream && contentType.includes('text/event-stream') && result.response.body) {
    const streamed = await readChatStream(result.response.body, result.response.status, onDelta, deps.signal);
    if (unsupported && streamed.kind === 'ok' && !streamed.meta?.notices?.length) {
      return { ...streamed, meta: { ...streamed.meta, notices: [UNSUPPORTED_NOTICE] } };
    }
    return streamed;
  }

  const rawText = await result.response.text().catch(() => '');
  if (deps.signal?.aborted) return { kind: 'stopped' };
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

  const routrix = extractRoutrixMeta(parsed);
  const notices = routrix.notices.length ? routrix.notices : unsupported ? [UNSUPPORTED_NOTICE] : [];
  const meta: ChatUsageMeta = {
    ...(routrix.aliases.length ? { aliases: routrix.aliases } : {}),
    ...(notices.length ? { notices } : {}),
    ...(routrix.approval ? { approval: routrix.approval } : {})
  };
  return {
    kind: 'ok',
    status: result.response.status,
    content: extracted.content,
    ...(extracted.reasoning ? { reasoning: extracted.reasoning } : {}),
    model: extracted.model,
    usage: extracted.usage,
    ...(Object.keys(meta).length ? { meta } : {})
  };
}
