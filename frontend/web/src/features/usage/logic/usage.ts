import { fetchUsageAll } from '../services/usage-api';

export * from './usage-pure';

/** Load usage summary statistics, history rows, and sanitized request details. */
export function loadUsageData() {
  return fetchUsageAll();
}
