import { getSession, login } from '../services/auth-api';

export type LoginState = 'checking' | 'submitting' | 'unauthenticated' | 'invalid' | 'unavailable';

export async function initialLoginState(): Promise<LoginState> {
  const session = await getSession();
  if (session === 'authenticated') window.location.replace('/dashboard/chat');
  return session === 'unavailable' ? 'unavailable' : 'unauthenticated';
}

export async function submitLogin(password: string): Promise<LoginState> {
  const result = await login(password);
  if (result === 'authenticated') window.location.replace('/dashboard/chat');
  return result === 'unavailable' ? 'unavailable' : 'invalid';
}
