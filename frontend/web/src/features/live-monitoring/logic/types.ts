export type RequestStage = 'received' | 'routing' | 'attempt' | 'fallback' | 'streaming';
export type RequestStatus = 'active' | 'completed' | 'error' | 'cancelled';
export type LoopLevel = 'normal' | 'warn' | 'danger';

export interface StageEvent { stage: string; provider?: string; warning?: string; reason?: string }
export interface ContextBreakdown {
  system: number; history: number; tools: number; results: number; input: number; total: number;
  contextWindowMax: number | null;
}
export interface LoopSignal { level: LoopLevel; repeats: number; note: string }
export interface MonitoringRequest {
  id: number;
  model?: string;
  provider?: string;
  apiKeyLabel: string;
  clientHint: string | null;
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
export interface MonitoringMetrics {
  activeRequests: number; activeStreams: number; medianTtftMs: number | null;
  outputTokensPerSecond: number | null; queueDepth: number | null; retries: number | null;
  fallbacks: number; providerHealth: string | null; rateLimitPercent: number | null;
}
export interface GatewayHealth {
  uptimeSeconds: number; dbSizeBytes: number | null; rssBytes: number | null;
  activeConnections: number | null; sseConnections: number; cpuPercent: number | null;
  network: { received: number | null; transmitted: number | null } | null;
}
export interface MonitoringSnapshot {
  serverTimeMs: number; windowBuckets: number[]; activeRequests: MonitoringRequest[];
  recentRequests: MonitoringRequest[]; metrics: MonitoringMetrics; health: GatewayHealth | null;
}
export type MonitoringFilter = {
  search?: string; provider?: string; apiKeyLabel?: string; status?: string;
};
export type StreamStatus = 'connecting' | 'connected' | 'reconnecting' | 'paused' | 'denied';
