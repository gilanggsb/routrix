import type { ApiKeyMeta } from '../../../lib/api-client';
import type { DashboardState } from '../../auth/logic/session';
import type { SearchableSelectOption } from '../components/SearchableSelect.svelte';
import {
  buildApprovalResend,
  buildChatCompletionRequest,
  loadChatApiKeys,
  loadChatModels,
  loadChatToolAccess,
  pendingApproval,
  selectableModelCategory,
  sendGatewayChatAction,
  type ChatCompletionRequest,
  type ChatTurn,
  type ChatUsageMeta,
  type ChatUsageSummary,
  type SelectableModelOption
} from '../logic/chat';
import { dashboardSession } from './dashboard-session.svelte';

export interface ChatPaneState {
  turns: ChatTurn[];
  streamingDraft: string;
  streamingReasoning: string;
  failedPrompt: string;
  /** Partial reply of a failed turn. Shown only, never part of the history. */
  failedReply: { content: string; reasoning: string } | null;
  errorMsg: string;
  replyModel: string | null;
  usage: ChatUsageSummary | null;
  /** Usage is attached to this pane's requests. Needs the global opt-in. */
  usageAttached: boolean;
  /** A usage-attached request is pending. */
  usageReading: boolean;
  /** Privacy tools are attached to this pane's requests. Needs the global opt-in. */
  privacyAttached: boolean;
  /** A privacy-attached request is pending. */
  privacyReading: boolean;
  /** Usage tool data of the pending request. */
  liveMeta: ChatUsageMeta;
  /** The request that paused for an approval, to send it again with the answer. */
  approvalRequest: ChatCompletionRequest | null;
}

export function createPaneState(): ChatPaneState {
  return {
    turns: [],
    streamingDraft: '',
    streamingReasoning: '',
    failedPrompt: '',
    failedReply: null,
    errorMsg: '',
    replyModel: null,
    usage: null,
    usageAttached: false,
    usageReading: false,
    privacyAttached: false,
    privacyReading: false,
    liveMeta: {},
    approvalRequest: null
  };
}

/** Reactive state and dual-pane streaming orchestration for the Gateway Chat Playground. */
export class ChatState {
  sessionOverride = $state<DashboardState | null>(null);
  apiKeys = $state<ApiKeyMeta[]>([]);
  selectedApiKeyId = $state('');
  modelOptions = $state<SelectableModelOption[]>([]);
  modelInput = $state('');
  compareMode = $state(false);
  modelInputB = $state('');

  showSystemPrompt = $state(false);
  systemPrompt = $state('');
  userPrompt = $state('');
  streamEnabled = $state(true);
  /** Global opt-in from Settings. Null until loaded. The attach chip is disabled when off. */
  chatUsageAccess = $state<boolean | null>(null);
  /** Same as `chatUsageAccess`, for the privacy tools. */
  chatPrivacyAccess = $state<boolean | null>(null);
  sending = $state(false);
  pendingPrompt = $state('');
  private abortController: AbortController | null = null;

  paneA = $state<ChatPaneState>(createPaneState());
  paneB = $state<ChatPaneState>(createPaneState());

  apiKeySelectOptions = $derived<SearchableSelectOption[]>([
    { value: '', label: 'Dashboard Session', meta: 'Unrestricted' },
    ...this.apiKeys.map((key) => ({
      value: key.id,
      label: key.name,
      meta: key.accessRestricted ? 'Restricted' : 'Full Access'
    }))
  ]);

  modelSelectOptions = $derived<SearchableSelectOption[]>(
    this.modelOptions.map((opt) => ({
      value: opt.value,
      label: opt.label,
      meta: selectableModelCategory(opt)
    }))
  );

  init = async (): Promise<void> => {
    const [loadedModels, loadedKeys, toolAccess] = await Promise.all([
      loadChatModels(),
      loadChatApiKeys(),
      loadChatToolAccess()
    ]);
    this.modelOptions = loadedModels.options;
    this.apiKeys = loadedKeys;
    this.chatUsageAccess = toolAccess.usage;
    this.chatPrivacyAccess = toolAccess.privacy;

    if (loadedModels.options.length > 0 && !this.modelInput.trim()) {
      this.modelInput = loadedModels.options[0].value;
    }
    if (loadedModels.options.length > 1 && !this.modelInputB.trim()) {
      this.modelInputB = loadedModels.options[1].value;
    } else if (loadedModels.options.length > 0 && !this.modelInputB.trim()) {
      this.modelInputB = loadedModels.options[0].value;
    }
  };

  /** Toggle the usage attach for one pane. */
  toggleUsage = (pane: 'A' | 'B'): void => {
    const target = pane === 'A' ? this.paneA : this.paneB;
    target.usageAttached = !target.usageAttached;
  };

  /** Toggle the privacy attach for one pane. */
  togglePrivacy = (pane: 'A' | 'B'): void => {
    const target = pane === 'A' ? this.paneA : this.paneB;
    target.privacyAttached = !target.privacyAttached;
  };

  clearConversation = (): void => {
    const attachedA = this.paneA.usageAttached;
    const attachedB = this.paneB.usageAttached;
    const privacyA = this.paneA.privacyAttached;
    const privacyB = this.paneB.privacyAttached;
    this.paneA = createPaneState();
    this.paneB = createPaneState();
    this.paneA.usageAttached = attachedA;
    this.paneB.usageAttached = attachedB;
    this.paneA.privacyAttached = privacyA;
    this.paneB.privacyAttached = privacyB;
    this.pendingPrompt = '';
  };

  private async executePaneTurn(
    pane: ChatPaneState,
    targetModel: string,
    promptText: string,
    signal: AbortSignal,
    /** Set when the turn is sent again with an approval answer. It replaces the paused turn. */
    resend?: ChatCompletionRequest
  ): Promise<'signed-out' | 'stopped' | 'done'> {
    const request =
      resend ??
      buildChatCompletionRequest(
        targetModel,
        promptText,
        this.systemPrompt,
        pane.turns,
        this.streamEnabled,
        this.selectedApiKeyId,
        // The server also checks the opt-in. Here a flag turned off disables the chip and sends false.
        this.chatUsageAccess === true && pane.usageAttached,
        this.chatPrivacyAccess === true && pane.privacyAttached
      );
    if (!request) {
      pane.errorMsg = 'Select a target model/combo/alias and enter a prompt message.';
      return 'done';
    }
    pane.liveMeta = {};
    pane.usageReading = request.attachUsage === true;
    pane.privacyReading = request.attachPrivacy === true;
    try {
      const outcome = await sendGatewayChatAction(request, (delta) => {
        if (delta.meta) pane.liveMeta = delta.meta;
        pane.streamingDraft = delta.content;
        pane.streamingReasoning = delta.reasoning ?? '';
        if (delta.model) pane.replyModel = delta.model;
        if (delta.usage) pane.usage = delta.usage;
      }, { signal });
      if (outcome.kind === 'stopped') return 'stopped';
      if (outcome.kind === 'signed-out') return 'signed-out';
      if (outcome.kind === 'error') {
        pane.streamingDraft = '';
        pane.streamingReasoning = '';
        // A failed resend keeps the paused turn, so its prompt is already shown.
        pane.failedPrompt = resend ? '' : promptText;
        pane.failedReply = outcome.partial ?? null;
        pane.errorMsg = `Gateway error (${outcome.status}): ${outcome.error}`;
        return 'done';
      }
      const { approveError: _error, approvePrivacy: _privacy, ...asked } = request;
      pane.approvalRequest = outcome.meta?.approval ? asked : null;
      // A resend replaces the paused turn: keep the tool chips that turn already showed.
      const pausedTools = resend ? (pane.turns.at(-1)?.tools ?? []) : [];
      const tools = [...pausedTools, ...(outcome.meta?.tools ?? [])];
      pane.turns = [
        ...(resend ? pane.turns.slice(0, -2) : pane.turns),
        { role: 'user', content: promptText },
        {
          role: 'assistant',
          content: outcome.content,
          ...(outcome.reasoning ? { reasoning: outcome.reasoning } : {}),
          ...(outcome.meta ?? {}),
          ...(tools.length ? { tools } : {}),
          ...(signal.aborted ? { stopped: true } : {})
        }
      ];
      pane.streamingDraft = '';
      pane.streamingReasoning = '';
      pane.replyModel = outcome.model ?? request.model;
      pane.usage = outcome.usage;
      return 'done';
    } catch (error) {
      if (pane.streamingDraft || pane.streamingReasoning) {
        pane.failedReply = { content: pane.streamingDraft, reasoning: pane.streamingReasoning };
      }
      pane.streamingDraft = '';
      pane.streamingReasoning = '';
      pane.failedPrompt = resend ? '' : promptText;
      pane.errorMsg =
        error instanceof Error && error.message
          ? `Gateway error: ${error.message}`
          : 'Gateway request failed unexpectedly.';
      return 'done';
    } finally {
      pane.usageReading = false;
      pane.privacyReading = false;
      pane.liveMeta = {};
    }
  }

  stop = (): void => {
    this.abortController?.abort();
  };

  /** Answer the approval card of a pane: send its turn again with the decision. */
  answerApproval = async (pane: 'A' | 'B', allow: boolean): Promise<void> => {
    const target = pane === 'A' ? this.paneA : this.paneB;
    const approval = pendingApproval(target.turns);
    const request = target.approvalRequest;
    const prompt = request?.messages.at(-1)?.content;
    if (this.sending || !approval || !request || !prompt) return;

    const controller = new AbortController();
    this.abortController = controller;
    this.sending = true;
    target.errorMsg = '';
    target.failedReply = null;
    try {
      const resend = buildApprovalResend(request, approval.token, allow, approval.kind);
      const result = await this.executePaneTurn(target, request.model, prompt, controller.signal, resend);
      if (result === 'signed-out') {
        this.sessionOverride = 'signed-out';
        dashboardSession.markSignedOut();
      }
    } finally {
      this.sending = false;
      this.abortController = null;
    }
  };

  sendMessage = async (): Promise<void> => {
    this.paneA.errorMsg = '';
    this.paneA.failedPrompt = '';
    this.paneA.failedReply = null;
    this.paneB.errorMsg = '';
    this.paneB.failedPrompt = '';
    this.paneB.failedReply = null;

    const promptText = this.userPrompt.trim();
    if (!this.modelInput.trim() || !promptText) {
      this.paneA.errorMsg = 'Select a target model/combo/alias and enter a prompt message.';
      return;
    }
    if (this.compareMode && !this.modelInputB.trim()) {
      this.paneB.errorMsg = 'Select a comparison Model B.';
      return;
    }

    const controller = new AbortController();
    this.abortController = controller;
    this.sending = true;
    this.pendingPrompt = promptText;
    this.userPrompt = '';
    this.paneA.streamingDraft = '';
    this.paneB.streamingDraft = '';
    this.paneA.streamingReasoning = '';
    this.paneB.streamingReasoning = '';

    try {
      const results = await Promise.all([
        this.executePaneTurn(this.paneA, this.modelInput, promptText, controller.signal),
        this.compareMode
          ? this.executePaneTurn(this.paneB, this.modelInputB, promptText, controller.signal)
          : Promise.resolve(null)
      ]);
      if (results.includes('signed-out')) {
        this.sessionOverride = 'signed-out';
        dashboardSession.markSignedOut();
      } else if (results.every((result) => result === null || result === 'stopped')) {
        // Nothing was answered, so give the prompt back for editing.
        this.userPrompt = promptText;
      }
    } finally {
      this.pendingPrompt = '';
      this.sending = false;
      this.abortController = null;
    }
  };
}
