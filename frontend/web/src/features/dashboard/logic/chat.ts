import { API_ROUTES, APP_ROUTES } from '../../../lib/routes';
import { authenticatedMutation } from '../../auth/services/auth-api';
import { fetchModelsAndCombos } from '../../models/services/models-api';
import {
  collectSelectableModels,
  extractChatResponse,
  extractSseDelta,
  parseSseEvents,
  type ChatCompletionRequest,
  type ChatUsageSummary,
  type SelectableModelOption
} from './chat-pure';

export * from './chat-pure';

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

/** Load aliases, combos, and configured models for the `/dashboard/chat` selector. */
export async function loadChatModels(): Promise<{
  options: SelectableModelOption[];
  error: string;
}> {
  const { aliases, combos, models, error } = await fetchModelsAndCombos();
  return {
    options: collectSelectableModels(aliases, combos, models),
    error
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

/** Send an OpenAI-compatible chat completion request (non-streaming or SSE streaming). */
export async function sendGatewayChatAction(
  payload: ChatCompletionRequest,
  onDelta?: (delta: { content: string; model: string | null; usage: ChatUsageSummary | null }) => void
): Promise<GatewayChatOutcome> {
  const result = await authenticatedMutation(API_ROUTES.dashboardChatCompletions, 'POST', payload);
  if (result.kind === 'denied' || (result.kind === 'response' && result.response.status === 401)) {
    if (typeof window !== 'undefined') {
      window.location.replace(APP_ROUTES.login);
    }
    return { kind: 'signed-out' };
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
