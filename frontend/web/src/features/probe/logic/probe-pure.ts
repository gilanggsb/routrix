export const PROBE_ACCURACY_SUMMARY =
  'In tests with 90 models, one round at 95% or higher was right 153 of 154 times. Two rounds that agree at 80% or higher were right 160 of 167 times.';

export type ProbeMode = 'provider' | 'model' | 'custom';
export type ProbeProtocol = 'chat_completions' | 'responses' | 'messages';
export type ProbeTab = 'run' | 'history';


export type VerdictLevel =
  | 'verified'
  | 'twin_match'
  | 'same_family'
  | 'likely_substituted'
  | 'inconsistent'
  | 'inconclusive'
  | 'unverifiable'
  | 'failed';

export type SampleState = 'queued' | 'waiting' | 'streaming' | 'complete' | 'failed';

export interface SampleProgress {
  index: number;
  state: SampleState;
  parsedCount: number;
  expectedCount: number;
  error: string | null;
}

export interface ProbeSampleDetail {
  round: number;
  index: number;
  prompt: string;
  text: string;
  textTruncated: boolean;
  elapsedMs: number;
  firstReplyMs: number | null;
}

export function sampleDrawerStatusText(state: SampleState): string {
  switch (state) {
    case 'queued':
      return 'Queued';
    case 'waiting':
      return 'Waiting';
    case 'streaming':
      return 'Answering';
    case 'complete':
      return 'Answered';
    case 'failed':
      return 'Failed';
  }
}

export function formatSampleDuration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms)) return '—';
  const secs = Math.max(0, ms) / 1000;
  return secs < 10 ? `${secs.toFixed(1)} s` : `${Math.round(secs)} s`;
}

export interface ProbeCandidate {
  model: string;
  displayName: string;
  family: string;
  familyName: string;
  score: number;
  probability: number | null;
}

export interface ProbeAnalysis {
  decision: 'scored' | 'partial' | 'unscorable' | 'not_model';
  prediction: string;
  predictionName: string;
  familyPrediction: string;
  familyPredictionName: string;
  probability: number | null;
  results: ProbeCandidate[];
  usedOutputs: number;
  error: string | null;
}

export interface RoundOutcome {
  round: number;
  analysis: ProbeAnalysis | null;
  validSamples: number;
  totalSamples: number;
  error: string | null;
}

export interface VerdictResult {
  level: VerdictLevel;
  confident: boolean;
  detectedModel: string | null;
  detectedName: string | null;
  detectedFamily: string | null;
  confidence: number | null;
  reason: string;
}

export interface ProbeRunSnapshot {
  id: string;
  status: 'preparing' | 'running' | 'completed' | 'cancelled' | 'failed';
  mode: ProbeMode;
  target: string;
  protocol: ProbeProtocol;
  claim: string;
  currentRound: number;
  samples: SampleProgress[];
  rounds: RoundOutcome[];
  verdict: VerdictResult | null;
  referenceVersion: string | null;
  startedAt: string;
  finishedAt: string | null;
  error: string | null;
}

export interface ProbeRunRecord {
  id: string;
  createdAt: string;
  mode: string;
  target: string;
  protocol: string;
  claim: string;
  verdict: string;
  topModel: string | null;
  confidence: number | null;
  rounds: number;
  validSamples: number;
  referenceVersion: string;
  roundsDetail: Array<{
    round: number;
    validSamples: number;
    totalSamples: number;
    top3: Array<{
      model: string;
      displayName: string;
      family: string;
      probability: number | null;
    }>;
    error: string | null;
  }> | null;
}

export interface ProbeHistoryPage {
  items: ProbeRunRecord[];
  total: number;
  page: number;
  pageSize: number;
  totalPages: number;
}

export interface ProbeHistoryFilters {
  search: string;
  mode: string;
  protocol: string;
  verdict: string;
  timeRange: 'all' | '24h' | '7d' | '30d';
}

export interface LibraryModel {
  id: string;
  displayName: string;
  family: string;
  familyName: string;
}

export interface CustomModelItem {
  id: string;
  ownedBy: string | null;
}

export interface ProviderConnectionOption {
  id: string;
  name: string;
  prefix: string;
  isActive: boolean;
  models: string[];
}

export interface ProviderGroupOption {
  id: string;
  name: string;
  prefix: string;
  connections: ProviderConnectionOption[];
  models: string[];
}

export interface ModelComboOption {
  value: string;
  label: string;
  kind: 'Combo' | 'Alias' | 'Model';
  meta: string;
}

export function parseProbeTab(search: string): ProbeTab {
  const raw = new URLSearchParams(search).get('tab');
  return raw === 'history' ? 'history' : 'run';
}

export function probeTabQuery(tab: ProbeTab): string {
  return tab === 'history' ? '?tab=history' : '';
}

export function verdictLabel(level: string): string {
  switch (level) {
    case 'verified':
      return 'Verified';
    case 'twin_match':
      return 'Twin Match';
    case 'same_family':
      return 'Same Family';
    case 'likely_substituted':
      return 'Likely Substituted';
    case 'inconsistent':
      return 'Inconsistent';
    case 'inconclusive':
      return 'Inconclusive';
    case 'unverifiable':
      return 'Unverifiable';
    case 'failed':
      return 'Failed';
    default:
      return level;
  }
}

export function verdictTone(level: string): 'ok' | 'warn' | 'danger' | 'muted' {
  switch (level) {
    case 'verified':
    case 'twin_match':
      return 'ok';
    case 'same_family':
    case 'inconsistent':
    case 'inconclusive':
      return 'warn';
    case 'likely_substituted':
    case 'failed':
      return 'danger';
    default:
      return 'muted';
  }
}

export function protocolLabel(protocol: string): string {
  switch (protocol) {
    case 'chat_completions':
      return 'Chat Completions';
    case 'responses':
      return 'Responses';
    case 'messages':
      return 'Messages';
    default:
      return protocol;
  }
}

export function modeLabel(mode: string): string {
  switch (mode) {
    case 'provider':
      return 'Provider';
    case 'model':
      return 'Model / Combo';
    case 'custom':
      return 'Custom endpoint';
    default:
      return mode;
  }
}

export function formatConfidence(conf: number | null | undefined): string {
  if (conf === null || conf === undefined || !Number.isFinite(conf)) return '—';
  return `${(conf * 100).toFixed(1)}%`;
}

export interface VerdictDescription {
  sure: string;
  behavesLike: string;
  sentence: string;
}

function formatSure(level: VerdictLevel, confidence: number | null | undefined): string {
  if (level === 'unverifiable') return 'No model to compare with';
  if (level === 'inconsistent') return 'Not settled';
  if (confidence === null || confidence === undefined || !Number.isFinite(confidence)) {
    return 'No answer to judge';
  }
  const pct = Math.round(confidence * 100);
  if (confidence >= 0.95) return `Very sure (${pct}%)`;
  if (confidence >= 0.8) return `Sure (${pct}%)`;
  return `Not sure (${pct}%)`;
}

/** A stopped check that judged nothing must not read as a provider failure. */
export function isStoppedWithoutResult(run: ProbeRunSnapshot): boolean {
  return run.status === 'cancelled' && (run.verdict?.level ?? 'failed') === 'failed';
}

export function describeVerdict(run: ProbeRunSnapshot): VerdictDescription {
  if (isStoppedWithoutResult(run)) {
    return {
      sure: 'No result',
      behavesLike: 'Not checked',
      sentence:
        'This check was stopped before it could judge the model. Check again when you are ready.'
    };
  }
  const verdict = run.verdict;
  const level: VerdictLevel = verdict?.level ?? 'failed';
  const sure = formatSure(level, verdict?.confidence);
  const expected = run.claim.trim() || run.target.trim() || 'the expected model';
  const detected = verdict?.detectedName?.trim() || verdict?.detectedModel?.trim() || '';

  switch (level) {
    case 'verified': {
      const model = detected || expected;
      return {
        sure,
        behavesLike: model,
        sentence: `This is the model you expected. It behaves like ${model}. Nothing to do.`
      };
    }
    case 'twin_match': {
      const model = detected || expected;
      return {
        sure,
        behavesLike: model,
        sentence: `This matches the model you expected. The name you use is an alias or a very close version of ${expected}. Nothing to do.`
      };
    }
    case 'same_family': {
      const model = detected || 'Unknown';
      return {
        sure,
        behavesLike: model,
        sentence: `Same family, but not the same model. You expected ${expected}, but it behaves like ${model}. Check once more. If it is the same, ask your provider which version they serve.`
      };
    }
    case 'likely_substituted': {
      const model = detected || 'Unknown';
      return {
        sure,
        behavesLike: model,
        sentence: `This is not the model you expected. You expected ${expected}, but it behaves like ${model}. Check once more. If it is the same, ask your provider.`
      };
    }
    case 'inconsistent':
      return {
        sure,
        behavesLike: 'Different models',
        sentence:
          'The answers changed between rounds. The provider may be mixing models, or a fallback answered. If you checked a combo, check each provider on its own.'
      };
    case 'inconclusive':
      return {
        sure,
        behavesLike: detected ? `Maybe ${detected}` : 'Unknown',
        sentence: detected
          ? `Not enough evidence to decide. The closest guess is ${detected}, but we are not sure enough. Check again later.`
          : 'Not enough evidence to decide. We are not sure enough which model answered. Check again later.'
      };
    case 'unverifiable':
      return {
        sure,
        behavesLike: 'Not compared',
        sentence:
          "We can't check this model. The model you expected is not in our list of known models. Choose the model it should be in step 2, then check again."
      };
    case 'failed':
    default:
      return {
        sure,
        behavesLike: 'Unknown',
        sentence:
          'The check did not finish. The provider did not send any usable answer. Test the connection on the Providers page, then check again.'
      };
  }
}

export function autoMapClaimPreview(rawName: string, library: readonly LibraryModel[]): LibraryModel | null {
  const trimmed = rawName.trim();
  if (!trimmed || library.length === 0) return null;
  const noProvider = trimmed.split('/').pop()?.trim() ?? trimmed;
  const noColon = noProvider.split(':')[0]?.trim() ?? noProvider;
  const lower = noColon.toLowerCase();
  const strippedDate = lower
    .replace(/-\d{4}-\d{2}-\d{2}$/, '')
    .replace(/-\d{8}$/, '');

  return (
    library.find((m) => m.id.toLowerCase() === lower) ??
    library.find((m) => m.id.toLowerCase() === strippedDate) ??
    library.find((m) => m.displayName.toLowerCase() === lower) ??
    null
  );
}

export function buildHistoryQueryString(filters: ProbeHistoryFilters, page: number, nowMs = Date.now()): string {
  const params = new URLSearchParams();
  params.set('page', String(Math.max(1, page)));
  params.set('pageSize', '10');
  if (filters.search.trim()) params.set('search', filters.search.trim());
  if (filters.mode) params.set('mode', filters.mode);
  if (filters.protocol) params.set('protocol', filters.protocol);
  if (filters.verdict) params.set('verdict', filters.verdict);
  if (filters.timeRange !== 'all') {
    const hours = filters.timeRange === '24h' ? 24 : filters.timeRange === '7d' ? 24 * 7 : 24 * 30;
    const fromIso = new Date(nowMs - hours * 3600 * 1000).toISOString().replace(/\.\d{3}Z$/, 'Z');
    params.set('from', fromIso);
  }
  return params.toString();
}
