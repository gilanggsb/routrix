import { onPasswordChangeRequired } from '../../auth/services/auth-api';
import { endSession, requireSession, type DashboardState } from '../../auth/logic/session';
import { probeHealth } from '../logic/shell';

/** Shared reactive dashboard session and server health state across routes. */
export class DashboardSessionState {
  sessionState = $state<DashboardState>('checking');
  healthOk = $state<boolean | null>(null);
  signingOut = $state(false);
  mustChangePassword = $derived(this.sessionState === 'password-change-required');

  /** Subscribe to forced password-change events and refresh session/health on mount. */
  mount(): () => void {
    this.signingOut = false;
    if (this.sessionState === 'signed-out') {
      this.sessionState = 'checking';
    }
    const unsubscribe = onPasswordChangeRequired(() => {
      this.sessionState = 'password-change-required';
    });
    void (async () => {
      this.sessionState = await requireSession();
      this.healthOk = await probeHealth();
    })();
    return unsubscribe;
  }

  markAuthenticated(): void {
    this.sessionState = 'authenticated';
  }

  markSignedOut(): void {
    this.sessionState = 'signed-out';
  }

  async signOut(): Promise<void> {
    this.signingOut = true;
    // The forced form stays up: 'submitting' would mount the data-loading children.
    if (!this.mustChangePassword) this.sessionState = 'submitting';
    this.sessionState = await endSession();
  }
}

export const dashboardSession = new DashboardSessionState();
