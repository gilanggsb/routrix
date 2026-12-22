export const APP_ROUTES = {
  home: '/',
  dashboard: '/dashboard',
  chat: '/dashboard/chat',
  login: '/dashboard/login',
  fixture: '/dashboard/fixture',
  providers: '/dashboard/providers',
  keys: '/dashboard/keys',
  models: '/dashboard/models',
  proxyPools: '/dashboard/proxy-pools',
  usage: '/dashboard/usage',
  consoleLog: '/dashboard/console-log',
  settings: '/dashboard/settings',
  liveMonitoring: '/dashboard/live-monitoring'
} as const;

export const API_ROUTES = {
  health: '/api/health',
  auth: {
    session: '/api/auth/session',
    login: '/api/auth/login',
    refresh: '/api/auth/refresh',
    csrf: '/api/auth/csrf',
    logout: '/api/auth/logout',
    password: '/api/auth/password'
  },
  dashboardChatCompletions: '/api/dashboard/chat/completions',
  providers: '/api/providers',
  providerById: (id: string) => `/api/providers/${encodeURIComponent(id)}`,
  providerModelsById: (id: string) => `/api/providers/${encodeURIComponent(id)}/models`,
  providersValidate: '/api/providers/validate',
  providerNodes: '/api/provider-nodes',
  providerNodeById: (id: string) => `/api/provider-nodes/${encodeURIComponent(id)}`,
  providerNodesValidate: '/api/provider-nodes/validate',
  keys: '/api/keys',
  keyById: (id: string) => `/api/keys/${encodeURIComponent(id)}`,
  models: '/api/models',
  modelAlias: '/api/models/alias',
  modelAliasByName: (alias: string) => `/api/models/alias/${encodeURIComponent(alias)}`,
  combos: '/api/combos',
  comboById: (id: string) => `/api/combos/${encodeURIComponent(id)}`,
  proxyPools: '/api/proxy-pools',
  proxyPoolById: (id: string) => `/api/proxy-pools/${encodeURIComponent(id)}`,
  proxyPoolTestById: (id: string) => `/api/proxy-pools/${encodeURIComponent(id)}/test`,
  pricing: '/api/pricing',
  pricingSync: '/api/pricing/sync',
  pricingByModel: (model: string) => `/api/pricing?model=${encodeURIComponent(model)}`,
  usageStats: '/api/usage/stats',
  usageStream: '/api/usage/stream',
  usageHistory: '/api/usage/history',
  usageBreakdown: '/api/usage/breakdown',
  usageRequestDetails: '/api/usage/request-details',
  usageRequestDetailsOptions: '/api/usage/request-details/options',
  consoleLogs: '/api/console-logs',
  consoleLogsStream: '/api/console-logs/stream',
  monitoringStream: '/api/monitoring/stream',
  monitoringHistory: '/api/monitoring/history',
  settings: '/api/settings',
  settingsRequireLogin: '/api/settings/require-login',
  settingsDatabase: '/api/settings/database',
  privacyScan: '/api/privacy/scan'
} as const;

export const AUTH_HEADERS = {
  csrfToken: 'x-csrf-token',
  reauthPassword: 'x-routrix-reauth-password',
  backupPassphrase: 'x-routrix-backup-passphrase',
  dashboardAuth: 'x-routrix-dashboard-auth'
} as const;
