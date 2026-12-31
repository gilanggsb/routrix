import { API_ROUTES, APP_ROUTES } from '../../../lib/routes.ts';

export type NavIconKey =
  | 'overview'
  | 'providers'
  | 'keys'
  | 'models'
  | 'proxy-pools'
  | 'usage'
  | 'privacy'
  | 'console-log'
  | 'live-monitoring'
  | 'probe'
  | 'settings'
  | 'chat';

export interface DashboardNavItem {
  href: string;
  label: string;
  iconKey: NavIconKey;
}

export const DASHBOARD_NAV_ITEMS: ReadonlyArray<DashboardNavItem> = [
  { href: APP_ROUTES.dashboard, label: 'Overview', iconKey: 'overview' },
  { href: APP_ROUTES.providers, label: 'Providers', iconKey: 'providers' },
  { href: APP_ROUTES.keys, label: 'API Keys', iconKey: 'keys' },
  { href: APP_ROUTES.models, label: 'Combos & Model Alias', iconKey: 'models' },
  { href: APP_ROUTES.proxyPools, label: 'Proxy Pools', iconKey: 'proxy-pools' },
  { href: APP_ROUTES.usage, label: 'Usage', iconKey: 'usage' },
  { href: APP_ROUTES.privacy, label: 'Privacy', iconKey: 'privacy' },
  { href: APP_ROUTES.consoleLog, label: 'Console Log', iconKey: 'console-log' },
  { href: APP_ROUTES.liveMonitoring, label: 'Live Monitoring', iconKey: 'live-monitoring' },
  { href: APP_ROUTES.probe, label: 'Probe Model', iconKey: 'probe' },
  { href: APP_ROUTES.settings, label: 'Settings', iconKey: 'settings' },
  { href: APP_ROUTES.playground, label: 'Playground', iconKey: 'chat' }
];

/** Map health probe status to sidebar status indicator copy. */
export function healthStatusText(healthOk: boolean | null): string {
  if (healthOk === true) return 'API Healthy (204)';
  if (healthOk === false) return 'Health Unreachable';
  return 'Checking…';
}

/** Check whether the server health endpoint returns HTTP 204. */
export async function probeHealth(fetchFn: typeof fetch = fetch): Promise<boolean> {
  try {
    const res = await fetchFn(API_ROUTES.health, { cache: 'no-store' });
    return res.status === 204;
  } catch {
    return false;
  }
}
