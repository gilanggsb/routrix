import { API_ROUTES, APP_ROUTES } from '../../../lib/routes';
import { authenticatedMutation } from '../../auth/services/auth-api';
import { fetchModelsAndCombos } from '../../models/services/models-api';
import {
  collectSelectableModels,
  extractChatResponse,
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

/** Send a real OpenAI-compatible chat completion request through `/api/dashboard/chat/completions`. */
export async function sendGatewayChatAction(
  payload: ChatCompletionRequest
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

  const rawText = await result.response.text().catch(() => '');
  let parsed: unknown = null;
  if (rawText.trim()) {
    try {
      parsed = JSON.parse(rawText);
    } catch {
      parsed = null;
    }
  }

  const extracted = extractChatResponse(parsed);
  if (!result.response.ok) {
    const fallback =
      rawText.trim() && parsed === null
        ? rawText.trim()
        : `Gateway request failed (${result.response.status}).`;
    return {
      kind: 'error',
      status: result.response.status,
      error: extracted.ok ? fallback : extracted.error === 'Empty or unrecognized gateway response.' ? fallback : extracted.error
    };
  }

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
