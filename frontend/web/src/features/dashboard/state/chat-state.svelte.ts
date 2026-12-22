import type { ApiKeyMeta } from '../../../lib/api-client';
import type { DashboardState } from '../../auth/logic/session';
import type { SearchableSelectOption } from '../components/SearchableSelect.svelte';
import {
  buildChatCompletionRequest,
  loadChatApiKeys,
  loadChatModels,
  selectableModelCategory,
  sendGatewayChatAction,
  type ChatTurn,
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
    usage: null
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
    const [loadedModels, loadedKeys] = await Promise.all([loadChatModels(), loadChatApiKeys()]);
    this.modelOptions = loadedModels.options;
    this.apiKeys = loadedKeys;

    if (loadedModels.options.length > 0 && !this.modelInput.trim()) {
      this.modelInput = loadedModels.options[0].value;
    }
    if (loadedModels.options.length > 1 && !this.modelInputB.trim()) {
      this.modelInputB = loadedModels.options[1].value;
    } else if (loadedModels.options.length > 0 && !this.modelInputB.trim()) {
      this.modelInputB = loadedModels.options[0].value;
    }
  };

  clearConversation = (): void => {
    this.paneA = createPaneState();
    this.paneB = createPaneState();
    this.pendingPrompt = '';
  };

  private async executePaneTurn(
    pane: ChatPaneState,
    targetModel: string,
    promptText: string,
    signal: AbortSignal
  ): Promise<'signed-out' | 'stopped' | 'done'> {
    const request = buildChatCompletionRequest(
      targetModel,
      promptText,
      this.systemPrompt,
      pane.turns,
      this.streamEnabled,
      this.selectedApiKeyId
    );
    if (!request) {
      pane.errorMsg = 'Select a target model/combo/alias and enter a prompt message.';
      return 'done';
    }
    try {
      const outcome = await sendGatewayChatAction(request, (delta) => {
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
        pane.failedPrompt = promptText;
        pane.failedReply = outcome.partial ?? null;
        pane.errorMsg = `Gateway error (${outcome.status}): ${outcome.error}`;
        return 'done';
      }
      pane.turns = [
        ...pane.turns,
        { role: 'user', content: promptText },
        {
          role: 'assistant',
          content: outcome.content,
          ...(outcome.reasoning ? { reasoning: outcome.reasoning } : {}),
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
      pane.failedPrompt = promptText;
      pane.errorMsg =
        error instanceof Error && error.message
          ? `Gateway error: ${error.message}`
          : 'Gateway request failed unexpectedly.';
      return 'done';
    }
  }

  stop = (): void => {
    this.abortController?.abort();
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
