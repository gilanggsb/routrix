import { authenticatedMutation, getSession, logout } from '../services/auth-api';

export type DashboardState =
  | 'checking'
  | 'authenticated'
  | 'submitting'
  | 'chat-unavailable'
  | 'auth-unavailable'
  | 'signed-out';

export async function requireSession(): Promise<DashboardState> {
  const result = await getSession();
  if (result === 'denied') {
    window.location.replace('/dashboard/login');
    return 'signed-out';
  }
  return result === 'authenticated' ? 'authenticated' : 'auth-unavailable';
}

export async function submitChat(): Promise<DashboardState> {
  const result = await authenticatedMutation('/api/dashboard/chat/completions', 'POST', {
    requireLogin: true,
    modelAlias: 'production-local'
  });
  if (result.kind === 'denied' || (result.kind === 'response' && result.response.status === 401)) {
    window.location.replace('/dashboard/login');
    return 'signed-out';
  }
  if (result.kind !== 'response') return 'auth-unavailable';
  if (result.response.status === 503 && (await getSession()) !== 'authenticated') {
    return 'auth-unavailable';
  }
  return 'chat-unavailable';
}

export async function endSession(): Promise<DashboardState> {
  await logout();
  window.location.replace('/dashboard/login');
  return 'signed-out';
}
