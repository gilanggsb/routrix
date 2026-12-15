import { API_ROUTES, APP_ROUTES } from '../../../lib/routes.ts';
import {
  authenticatedMutation,
  confirmSessionDenied,
  fetchDefaultPassword,
  getSession,
  logout
} from '../services/auth-api.ts';

export type DashboardState =
  | 'checking'
  | 'authenticated'
  | 'submitting'
  | 'chat-unavailable'
  | 'auth-unavailable'
  | 'password-change-required'
  | 'signed-out';

export async function requireSession(): Promise<DashboardState> {
  const result = await getSession();
  if (result === 'denied') {
    window.location.replace(APP_ROUTES.login);
    return 'signed-out';
  }
  if (result !== 'authenticated') return 'auth-unavailable';
  return (await fetchDefaultPassword()) ? 'password-change-required' : 'authenticated';
}

export async function submitChat(
  deps: {
    mutate?: typeof authenticatedMutation;
    checkSession?: typeof getSession;
    redirect?: (url: string) => void;
  } = {}
): Promise<DashboardState> {
  const mutate = deps.mutate ?? authenticatedMutation;
  const checkSession = deps.checkSession ?? getSession;
  const result = await mutate(API_ROUTES.dashboardChatCompletions, 'POST', {
    requireLogin: true,
    modelAlias: 'production-local'
  });
  if (result.kind === 'denied' || (result.kind === 'response' && result.response.status === 401)) {
    if (await confirmSessionDenied(checkSession, deps.redirect)) {
      return 'signed-out';
    }
    return 'chat-unavailable';
  }
  if (result.kind === 'password-change-required') return 'password-change-required';
  if (result.kind !== 'response') return 'auth-unavailable';
  if (result.response.status === 503 && (await checkSession()) !== 'authenticated') {
    return 'auth-unavailable';
  }
  return 'chat-unavailable';
}

export async function endSession(): Promise<DashboardState> {
  await logout();
  window.location.replace(APP_ROUTES.login);
  return 'signed-out';
}
