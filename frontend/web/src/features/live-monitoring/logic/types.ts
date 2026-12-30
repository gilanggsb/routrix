export type RequestStage = 'received' | 'routing' | 'attempt' | 'fallback' | 'streaming';
export type RequestStatus = 'active' | 'completed' | 'error' | 'cancelled';
export type LoopLevel = 'normal' | 'warn' | 'danger';

export interface StageEvent {
  stage: string;
  /** Error stage only, with `reason` as a gateway failure code. */
  status?: number;
  provider?: string;
  warning?: string | { upstreamStatus?: number; transport?: unknown };
  reason?: string | { upstreamStatus?: number; transport?: unknown };
  elapsedMs?: number;
  deltaMs?: number;
}
export interface ContextBreakdown {
  system: number; history: number; tools: number; results: number; input: number; total: number;
  contextWindowMax: number | null;
}
export interface LoopSignal { level: LoopLevel; repeats: number; note: string }
export interface MonitoringRequest {
  id: number;
  startedAtMs?: number;
  model?: string;
  provider?: string;
  apiKeyLabel: string;
  clientHint: string | null;
  requestHeaderBytes?: number | null;
  requestBodyBytes?: number | null;
  stage: RequestStage | RequestStatus;
  status: RequestStatus;
  stages: StageEvent[];
  contextBreakdown: ContextBreakdown | null;
  agentLoop: LoopSignal | null;
  ttftMs: number | null;
  responseBytes: number | null;
  responseChunks: number | null;
  outputTokens: number | null;
  tokensPerSecond: number | null;
}
export interface ModelConcurrencySeries {
  model: string;
  counts: number[];
}
export interface MonitoringMetrics {
  activeRequests: number; activeStreams: number; medianTtftMs: number | null;
  outputTokensPerSecond: number | null; queueDepth: number | null; retries: number | null;
  fallbacks: number; providerHealth: string | null; rateLimitPercent: number | null;
}
export interface HealthHistorySample {
  timestampMs: number;
  cpuPercent: number | null;
  rssBytes: number | null;
  networkBytesPerSec: number | null;
}
export interface ComponentHealth {
  name: string;
  status: string;
}
export interface GatewayHealth {
  uptimeSeconds: number; dbSizeBytes: number | null; rssBytes: number | null;
  activeConnections: number | null; sseConnections: number; cpuPercent: number | null;
  network: { received: number | null; transmitted: number | null } | null;
  history?: HealthHistorySample[];
  processes?: ComponentHealth[];
}
export interface MonitoringSnapshot {
  serverTimeMs: number;
  windowBuckets: number[];
  modelBuckets?: ModelConcurrencySeries[];
  bucketGaps?: boolean[];
  activeRequests: MonitoringRequest[];
  recentRequests: MonitoringRequest[];
  metrics: MonitoringMetrics;
  health: GatewayHealth | null;
}
export type MonitoringFilter = {
  search?: string; provider?: string; apiKeyLabel?: string; status?: string;
};
export type StreamStatus = 'connecting' | 'connected' | 'reconnecting' | 'paused' | 'denied';
