import type { ComboItem, ProviderConnection, ProviderNode } from '../../../lib/api-client.ts';
import type { CustomModelMeta } from '../../models/services/models-api.ts';
import {
  buildProviderCatalog,
  resolveProviderModelPrefix
} from '../../providers/logic/providers-pure.ts';
import { parsePrivacyApproval, type PrivacyApproval } from './chat-privacy-pure.ts';

export * from './chat-privacy-pure.ts';

export interface SelectableModelOption {
  value: string;
  label: string;
  kind: 'alias' | 'combo' | 'model';
  meta?: string;
}

export interface ChatCompletionMessage {
  role: 'system' | 'user' | 'assistant';
  content: string;
}

export type UsageToolStatus = 'running' | 'done' | 'error';

export interface UsageToolRun {
  name: string;
  status: UsageToolStatus;
  /** Missing on usage tool runs. */
  source?: 'privacy';
}

/** Alias -> display name pairs sent by the server for one request. */
export type UsageAliasEntries = readonly (readonly [string, string])[];

/** A `routrix` frame the server adds when the usage tool is attached. */
export type RoutrixEvent =
  | ({ type: 'tool' } & UsageToolRun)
  | { type: 'aliases'; entries: [string, string][] }
  | { type: 'notice'; text: string }
  | ({ type: 'approval' } & ChatApproval);

export type ChatApproval = ErrorBodyApproval | PrivacyApproval;

/** The server asks before the model may see the stored error body of one request. */
export interface ErrorBodyApproval {
  kind?: undefined;
  requestRef: string;
  token: string;
  provider: string;
  status: number;
}

/** Display-only usage tool data of a reply. Never sent back to the model. */
export interface ChatUsageMeta {
  tools?: UsageToolRun[];
  aliases?: [string, string][];
  notices?: string[];
  approval?: ChatApproval;
}

/** A turn shown in the playground; `reasoning`, `stopped`, and usage meta are display-only and never sent back. */
export type ChatTurn = ChatCompletionMessage &
  ChatUsageMeta & { reasoning?: string; stopped?: boolean };

export interface ChatCompletionRequest {
  model: string;
  messages: ChatCompletionMessage[];
  stream: boolean;
  apiKeyId?: string;
  attachUsage?: boolean;
  approveError?: { token: string; allow: boolean };
  attachPrivacy?: boolean;
  approvePrivacy?: { token: string; allow: boolean };
}

export interface ChatUsageSummary {
  promptTokens: number;
  completionTokens: number;
  totalTokens: number;
}

export type ExtractedChatResponse =
  | {
      ok: true;
      content: string;
      reasoning?: string;
      model: string | null;
      usage: ChatUsageSummary | null;
      error: '';
    }
  | {
      ok: false;
      content: '';
      model: string | null;
      usage: null;
      error: string;
    };

export interface SseDeltaResult {
  contentDelta: string;
  model: string | null;
  usage: ChatUsageSummary | null;
  done: boolean;
  error: string | null;
  errorCode?: string;
  reasoningDelta?: string;
  refusalDelta?: string;
  finished?: true;
}

/** Build deduplicated selectable model/alias/combo options for the chat playground. */
export function collectSelectableModels(
  aliases: Record<string, string>,
  combos: readonly ComboItem[],
  models: readonly string[] = []
): SelectableModelOption[] {
  const options: SelectableModelOption[] = [];
  const seen = new Set<string>();

  for (const [alias, target] of Object.entries(aliases).sort(([a], [b]) => a.localeCompare(b))) {
    const value = alias.trim();
    if (!value || seen.has(value)) continue;
    seen.add(value);
    const trimmedTarget = target.trim();
    const isSelfMapping = trimmedTarget.toLowerCase() === value.toLowerCase();
    options.push({
      value,
      label: trimmedTarget && !isSelfMapping ? `${value} -> ${trimmedTarget}` : value,
      kind: 'alias'
    });
  }

  for (const combo of combos) {
    const value = combo.name.trim();
    if (!value || seen.has(value)) continue;
    seen.add(value);
    options.push({
      value,
      label: `${value} (combo: ${combo.kind})`,
      kind: 'combo'
    });
  }

  for (const model of models) {
    const value = model.trim();
    if (!value || seen.has(value)) continue;
    seen.add(value);
    options.push({
      value,
      label: value,
      kind: 'model'
    });
  }

  return options;
}

/** Derive a concise category or provider label for the searchable model picker. */
export function selectableModelCategory(option: SelectableModelOption): string {
  if (option.meta?.trim()) return option.meta.trim();
  if (option.kind === 'alias') return 'Alias';
  if (option.kind === 'combo') return 'Combo';
  const slashIdx = option.value.indexOf('/');
  if (slashIdx > 0) return option.value.slice(0, slashIdx);
  return 'Model';
}

/** Build provider-scoped selectable options for the Playground Model dropdown. */
export function collectPlaygroundModelOptions(input: {
  aliases: Record<string, string>;
  combos: readonly ComboItem[];
  models?: readonly string[];
  customModels?: readonly CustomModelMeta[];
  connections?: readonly ProviderConnection[];
  nodes?: readonly ProviderNode[];
}): SelectableModelOption[] {
  const options: SelectableModelOption[] = [];
  const seen = new Set<string>();

  const catalog = buildProviderCatalog(input.connections ?? [], input.nodes ?? []);
  const prefixToProvider = new Map<string, string>();
  for (const card of [...catalog.customCards, ...catalog.builtinCards]) {
    const prefix = resolveProviderModelPrefix(card).toLowerCase();
    if (prefix && !prefixToProvider.has(prefix)) {
      prefixToProvider.set(prefix, card.name);
    }
    if (!prefixToProvider.has(card.id.toLowerCase())) {
      prefixToProvider.set(card.id.toLowerCase(), card.name);
    }
  }

  function providerLabelForModel(modelId: string, explicitName?: string | null): string {
    if (explicitName?.trim()) return explicitName.trim();
    const slashIdx = modelId.indexOf('/');
    if (slashIdx > 0) {
      const prefix = modelId.slice(0, slashIdx).trim().toLowerCase();
      const matched = prefixToProvider.get(prefix);
      if (matched) return matched;
      return modelId.slice(0, slashIdx).trim();
    }
    return 'Model';
  }

  // 1. Combos
  for (const combo of input.combos) {
    const value = combo.name.trim();
    if (!value || seen.has(value.toLowerCase())) continue;
    seen.add(value.toLowerCase());
    options.push({
      value,
      label: `${value} (${combo.kind})`,
      kind: 'combo',
      meta: 'Combo'
    });
  }

  // 2. Real Aliases (skip self-mappings like "foo": "foo")
  for (const [alias, target] of Object.entries(input.aliases).sort(([a], [b]) => a.localeCompare(b))) {
    const value = alias.trim();
    const trimmedTarget = target.trim();
    if (!value || !trimmedTarget || value.toLowerCase() === trimmedTarget.toLowerCase()) continue;
    if (seen.has(value.toLowerCase())) continue;
    seen.add(value.toLowerCase());
    options.push({
      value,
      label: `${value} -> ${trimmedTarget}`,
      kind: 'alias',
      meta: 'Alias'
    });
  }

  // 3. Custom models with resolved provider prefix
  const supersededRawIds = new Set<string>();
  for (const entry of input.customModels ?? []) {
    const rawId = entry.rawId.trim();
    const scopedId = entry.scopedId.trim();
    if (!scopedId) continue;
    if (rawId && rawId.toLowerCase() !== scopedId.toLowerCase()) {
      supersededRawIds.add(rawId.toLowerCase());
    }
    if (seen.has(scopedId.toLowerCase())) continue;
    seen.add(scopedId.toLowerCase());
    options.push({
      value: scopedId,
      label: scopedId,
      kind: 'model',
      meta: providerLabelForModel(scopedId, entry.providerName)
    });
  }

  // 4. Self-mapped provider models & any remaining models
  const remaining: string[] = [];
  for (const [alias, target] of Object.entries(input.aliases)) {
    const value = alias.trim();
    if (value && value.toLowerCase() === target.trim().toLowerCase()) {
      remaining.push(value);
    }
  }
  for (const model of input.models ?? []) {
    const value = model.trim();
    if (value && !supersededRawIds.has(value.toLowerCase())) {
      remaining.push(value);
    }
  }
  for (const value of remaining.sort((a, b) => a.localeCompare(b))) {
    if (seen.has(value.toLowerCase())) continue;
    seen.add(value.toLowerCase());
    options.push({
      value,
      label: value,
      kind: 'model',
      meta: providerLabelForModel(value)
    });
  }

  return options;
}

/** Filter selectable models, combos, and aliases by query against value, label, or category. */
export function filterSelectableModels(
  options: readonly SelectableModelOption[],
  query: string
): SelectableModelOption[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...options];
  return options.filter((opt) => {
    const category = selectableModelCategory(opt).toLowerCase();
    return (
      opt.value.toLowerCase().includes(needle) ||
      opt.label.toLowerCase().includes(needle) ||
      category.includes(needle)
    );
  });
}

/** Build an OpenAI-compatible chat completion request (single or multi-turn), or null if invalid. */
export function buildChatCompletionRequest(
  model: string,
  prompt: string,
  systemPrompt = '',
  history: readonly ChatCompletionMessage[] = [],
  stream = false,
  apiKeyId = '',
  attachUsage = false,
  attachPrivacy = false
): ChatCompletionRequest | null {
  const trimmedModel = model.trim();
  const trimmedPrompt = prompt.trim();
  if (!trimmedModel || !trimmedPrompt) return null;

  const messages: ChatCompletionMessage[] = [];
  const trimmedSystem = systemPrompt.trim();
  if (trimmedSystem) {
    messages.push({ role: 'system', content: trimmedSystem });
  }
  for (const turn of history) {
    if (turn.role === 'system') continue;
    const text = turn.content.trim();
    if (text) {
      messages.push({ role: turn.role, content: text });
    }
  }
  messages.push({ role: 'user', content: trimmedPrompt });

  const trimmedKeyId = apiKeyId.trim();
  return {
    model: trimmedModel,
    messages,
    stream,
    ...(trimmedKeyId ? { apiKeyId: trimmedKeyId } : {}),
    ...(attachUsage ? { attachUsage: true } : {}),
    ...(attachPrivacy ? { attachPrivacy: true } : {})
  };
}

/** The same turn again, with the user's answer. */
export function buildApprovalResend(
  request: ChatCompletionRequest,
  token: string,
  allow: boolean,
  kind?: ChatApproval['kind']
): ChatCompletionRequest {
  const answer = { token, allow };
  return kind === 'privacy'
    ? { ...request, approvePrivacy: answer }
    : { ...request, approveError: answer };
}

/** The approval that can still be answered: only the one on the latest turn. */
export function pendingApproval(turns: readonly ChatTurn[]): ChatApproval | null {
  return turns.at(-1)?.approval ?? null;
}

function parseApproval(value: unknown): ChatApproval | null {
  const obj = asRecord(value);
  if (obj?.kind === 'privacy') return parsePrivacyApproval(obj);
  if (typeof obj?.requestRef !== 'string' || typeof obj.token !== 'string' || !obj.token) return null;
  return {
    requestRef: obj.requestRef,
    token: obj.token,
    provider: typeof obj.provider === 'string' ? obj.provider : 'unknown provider',
    status: typeof obj.status === 'number' ? obj.status : 0
  };
}

const TOOL_STATUSES: readonly string[] = ['running', 'done', 'error'];

function parseAliasEntries(value: unknown): [string, string][] {
  if (!Array.isArray(value)) return [];
  const entries: [string, string][] = [];
  for (const item of value) {
    if (Array.isArray(item) && typeof item[0] === 'string' && typeof item[1] === 'string') {
      entries.push([item[0], item[1]]);
    }
  }
  return entries;
}

/** Parse the `routrix` object of an SSE `data` payload. Returns null for any other frame. */
export function extractRoutrixEvent(rawData: string): RoutrixEvent | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawData.trim());
  } catch {
    return null;
  }
  const frame = asRecord(asRecord(parsed)?.routrix);
  if (!frame) return null;
  if (frame.type === 'tool' && typeof frame.name === 'string' && TOOL_STATUSES.includes(frame.status as string)) {
    return {
      type: 'tool',
      name: frame.name,
      status: frame.status as UsageToolStatus,
      ...(frame.source === 'privacy' ? { source: 'privacy' as const } : {})
    };
  }
  if (frame.type === 'approval') {
    const approval = parseApproval(frame);
    return approval ? { type: 'approval', ...approval } : null;
  }
  if (frame.type === 'aliases') return { type: 'aliases', entries: parseAliasEntries(frame.entries) };
  if (frame.type === 'notice' && typeof frame.text === 'string' && frame.text) {
    return { type: 'notice', text: frame.text };
  }
  return null;
}

/** Usage tool data of a non-streaming response (`routrix: {aliases, notices, approval?}`). */
export function extractRoutrixMeta(body: unknown): {
  aliases: [string, string][];
  notices: string[];
  approval?: ChatApproval;
} {
  const meta = asRecord(asRecord(body)?.routrix);
  const notices = Array.isArray(meta?.notices)
    ? meta.notices.filter((n): n is string => typeof n === 'string' && n !== '')
    : [];
  const approval = parseApproval(meta?.approval);
  return { aliases: parseAliasEntries(meta?.aliases), notices, ...(approval ? { approval } : {}) };
}

/** Replace server aliases (`key_A`) with display names. Unknown aliases stay. Display only. */
export function dealiasText(text: string, entries: UsageAliasEntries | undefined): string {
  if (!text || !entries || entries.length === 0) return text;
  const names = new Map(entries.map(([alias, name]) => [alias, name]));
  const escaped = [...names.keys()]
    .filter(Boolean)
    .sort((a, b) => b.length - a.length)
    .map((alias) => alias.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  if (escaped.length === 0) return text;
  const pattern = new RegExp(`(?<![A-Za-z0-9_])(?:${escaped.join('|')})(?![A-Za-z0-9_])`, 'g');
  return text.replace(pattern, (match) => names.get(match) ?? match);
}

/** Shorten a long label for the usage chip. */
export function truncateLabel(label: string, max = 32): string {
  const chars = Array.from(label);
  return chars.length > max ? `${chars.slice(0, max - 1).join('')}…` : label;
}

function extractTextFromContent(content: unknown): string | null {
  if (typeof content === 'string') return content;
  if (Array.isArray(content)) {
    const parts = content
      .map((part) => {
        if (typeof part === 'string') return part;
        if (typeof part === 'object' && part !== null && 'text' in part) {
          const text = (part as { text?: unknown }).text;
          return typeof text === 'string' ? text : '';
        }
        return '';
      })
      .filter(Boolean);
    if (parts.length > 0) return parts.join('');
  }
  return null;
}

function extractMessageContent(choice: Record<string, unknown>): string | null {
  const message = choice.message;
  if (typeof message === 'object' && message !== null && !Array.isArray(message)) {
    const text = extractTextFromContent((message as { content?: unknown }).content);
    if (text !== null) return text;
  }
  if (typeof choice.text === 'string') return choice.text;
  return null;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** Reasoning and refusal text of a message or delta; absent fields become ''. */
function extractReasoningAndRefusal(source: unknown): { reasoning: string; refusal: string } {
  const obj = asRecord(source);
  const reasoning = [obj?.reasoning_content, obj?.reasoning].find(
    (value): value is string => typeof value === 'string' && value !== ''
  );
  return {
    reasoning: reasoning ?? '',
    refusal: typeof obj?.refusal === 'string' ? obj.refusal : ''
  };
}

function extractErrorCode(obj: Record<string, unknown>): string | null {
  const code = asRecord(obj.error)?.code ?? obj.code;
  return typeof code === 'string' && code ? code : null;
}

function extractErrorMessage(obj: Record<string, unknown>): string | null {
  const err = obj.error;
  if (typeof err === 'string' && err.trim()) return err.trim();
  if (typeof err === 'object' && err !== null && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim()) return msg.trim();
  }
  return null;
}

function extractUsageSummary(obj: Record<string, unknown>): ChatUsageSummary | null {
  const usage = obj.usage;
  if (typeof usage !== 'object' || usage === null || Array.isArray(usage)) return null;
  const u = usage as Record<string, unknown>;
  const promptTokens = typeof u.prompt_tokens === 'number' ? u.prompt_tokens : 0;
  const completionTokens = typeof u.completion_tokens === 'number' ? u.completion_tokens : 0;
  const totalTokens =
    typeof u.total_tokens === 'number' ? u.total_tokens : promptTokens + completionTokens;
  return { promptTokens, completionTokens, totalTokens };
}

/** Extract assistant content, model, usage, or error message from a gateway chat payload. */
export function extractChatResponse(body: unknown): ExtractedChatResponse {
  if (typeof body !== 'object' || body === null || Array.isArray(body)) {
    return {
      ok: false,
      content: '',
      model: null,
      usage: null,
      error: 'Empty or unrecognized gateway response.'
    };
  }

  const obj = body as Record<string, unknown>;
  const model = typeof obj.model === 'string' && obj.model.trim() ? obj.model.trim() : null;
  const errorText = extractErrorMessage(obj);
  if (errorText) {
    return {
      ok: false,
      content: '',
      model,
      usage: null,
      error: errorText
    };
  }

  const choices = obj.choices;
  if (!Array.isArray(choices) || choices.length === 0) {
    return {
      ok: false,
      content: '',
      model,
      usage: null,
      error: 'Gateway response contained no choices.'
    };
  }

  const first = choices[0];
  if (typeof first !== 'object' || first === null || Array.isArray(first)) {
    return {
      ok: false,
      content: '',
      model,
      usage: null,
      error: 'Gateway response choice was malformed.'
    };
  }

  const { reasoning, refusal } = extractReasoningAndRefusal((first as Record<string, unknown>).message);
  const text = extractMessageContent(first as Record<string, unknown>);
  const content = text || refusal || (text ?? (reasoning ? '' : null));
  if (content === null) {
    return {
      ok: false,
      content: '',
      model,
      usage: null,
      error: 'Gateway response choice contained no assistant text.'
    };
  }

  return {
    ok: true,
    content,
    ...(reasoning ? { reasoning } : {}),
    model,
    usage: extractUsageSummary(obj),
    error: ''
  };
}

/** Split an accumulated SSE text buffer into complete event `data` payloads and trailing remainder. */
export function parseSseEvents(buffer: string): { events: string[]; remainder: string } {
  const normalized = buffer.replace(/\r\n/g, '\n');
  const blocks = normalized.split('\n\n');
  const remainder = blocks.pop() ?? '';
  const events: string[] = [];

  for (const block of blocks) {
    const dataLines: string[] = [];
    for (const line of block.split('\n')) {
      if (line.startsWith('data:')) {
        dataLines.push(line.slice(5).trimStart());
      }
    }
    if (dataLines.length > 0) {
      events.push(dataLines.join('\n'));
    }
  }
  return { events, remainder };
}

/** Extract incremental delta text, model, usage, or terminal marker from a single SSE `data` payload. */
export function extractSseDelta(rawData: string): SseDeltaResult {
  const trimmed = rawData.trim();
  if (!trimmed) {
    return { contentDelta: '', model: null, usage: null, done: false, error: null };
  }
  if (trimmed === '[DONE]') {
    return { contentDelta: '', model: null, usage: null, done: true, error: null };
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return { contentDelta: '', model: null, usage: null, done: false, error: null };
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    return { contentDelta: '', model: null, usage: null, done: false, error: null };
  }

  const obj = parsed as Record<string, unknown>;
  const model = typeof obj.model === 'string' && obj.model.trim() ? obj.model.trim() : null;
  const usage = extractUsageSummary(obj);
  const error = extractErrorMessage(obj);
  if (error) {
    const errorCode = extractErrorCode(obj);
    return { contentDelta: '', model, usage, done: true, error, ...(errorCode ? { errorCode } : {}) };
  }

  let contentDelta = '';
  let reasoningDelta = '';
  let refusalDelta = '';
  let finished = false;
  const choices = obj.choices;
  if (Array.isArray(choices) && choices.length > 0) {
    const first = choices[0];
    if (typeof first === 'object' && first !== null && !Array.isArray(first)) {
      const choiceObj = first as Record<string, unknown>;
      const delta = choiceObj.delta;
      finished = typeof choiceObj.finish_reason === 'string';
      ({ reasoning: reasoningDelta, refusal: refusalDelta } = extractReasoningAndRefusal(
        delta ?? choiceObj.message
      ));
      if (typeof delta === 'object' && delta !== null && !Array.isArray(delta)) {
        const deltaText = extractTextFromContent((delta as { content?: unknown }).content);
        if (deltaText !== null) contentDelta = deltaText;
      } else {
        const msgText = extractMessageContent(choiceObj);
        if (msgText !== null) contentDelta = msgText;
      }
    }
  }

  return {
    contentDelta,
    model,
    usage,
    done: false,
    error: null,
    ...(reasoningDelta ? { reasoningDelta } : {}),
    ...(refusalDelta ? { refusalDelta } : {}),
    ...(finished ? { finished: true as const } : {})
  };
}
