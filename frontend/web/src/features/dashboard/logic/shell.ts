export type NavIconKey =
  | 'overview'
  | 'providers'
  | 'keys'
  | 'models'
  | 'proxy-pools'
  | 'usage'
  | 'settings'
  | 'chat';

export interface DashboardNavItem {
  href: string;
  label: string;
  iconKey: NavIconKey;
}

export const DASHBOARD_NAV_ITEMS: ReadonlyArray<DashboardNavItem> = [
  { href: '/dashboard', label: 'Overview', iconKey: 'overview' },
  { href: '/dashboard/providers', label: 'Providers', iconKey: 'providers' },
  { href: '/dashboard/keys', label: 'API Keys', iconKey: 'keys' },
  { href: '/dashboard/models', label: 'Models & Combos', iconKey: 'models' },
  { href: '/dashboard/proxy-pools', label: 'Proxy Pools', iconKey: 'proxy-pools' },
  { href: '/dashboard/usage', label: 'Usage', iconKey: 'usage' },
  { href: '/dashboard/settings', label: 'Settings', iconKey: 'settings' },
  { href: '/dashboard/chat', label: 'Local Chat', iconKey: 'chat' }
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
    const res = await fetchFn('/api/health', { cache: 'no-store' });
    return res.status === 204;
  } catch {
    return false;
  }
}
