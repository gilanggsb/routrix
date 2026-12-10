import { fixtureChat } from '../services/fixture-auth';

export type FixtureState = 'ready' | 'submitting' | 'synthetic' | 'denied' | 'unavailable';

/** Execute the E2E fixture smoke request and return the resulting fixture state. */
export async function runFixtureSmoke(): Promise<FixtureState> {
  return fixtureChat();
}
