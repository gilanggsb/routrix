import type { ModeChangeCopy, ModeChangeDialogState, PrivacyMode } from './privacy-types.ts';

/** True when the persistent warning should be shown (any mode other than off). */
export function shouldShowPrivacyWarning(mode: PrivacyMode): boolean {
  return mode !== 'off';
}

/** Human-readable label for a firewall mode. */
export function privacyModeLabel(mode: PrivacyMode): string {
  if (mode === 'off') return 'Off';
  if (mode === 'block') return 'Block';
  if (mode === 'redact') return 'Redact';
  return 'Log only';
}

/** Begin a mode change; opens confirmation dialog only when mode actually changes. */
export function requestModeChange(
  currentMode: PrivacyMode,
  nextMode: PrivacyMode
): ModeChangeDialogState {
  if (currentMode === nextMode) {
    return { open: false, currentMode, pendingMode: null };
  }
  return { open: true, currentMode, pendingMode: nextMode };
}

/** Cancel a pending mode change and keep the previous mode. */
export function cancelModeChange(state: ModeChangeDialogState): ModeChangeDialogState {
  return {
    open: false,
    currentMode: state.currentMode,
    pendingMode: null
  };
}

/** Confirmation dialog copy for switching to the target mode. */
export function getModeChangeCopy(nextMode: PrivacyMode): ModeChangeCopy {
  if (nextMode === 'block') {
    return {
      title: 'Switch to Block mode?',
      body: 'Requests containing sensitive data in categories set to Block will be rejected with HTTP 400. Clients may fail until sensitive data is removed. Prompts are scanned and findings are recorded without values.',
      confirmLabel: 'Enable Block mode',
      danger: true
    };
  }
  if (nextMode === 'redact') {
    return {
      title: 'Switch to Redact mode?',
      body: 'Values in categories set to Redact are replaced with placeholders such as <RTX_EMAIL_1> before the request reaches the provider. Routrix puts the original values back in the response. NIK and card numbers keep their last 4 digits in the placeholder. If a privacy check fails, the request is rejected and the reason is shown in Usage.',
      confirmLabel: 'Enable Redact mode',
      danger: false
    };
  }
  if (nextMode === 'off') {
    return {
      title: 'Turn off Privacy Firewall?',
      body: 'Prompts will no longer be scanned for secrets or personal data. Existing finding counts remain in past request details.',
      confirmLabel: 'Turn off firewall',
      danger: true
    };
  }
  return {
    title: 'Switch to Log only mode?',
    body: 'Prompts are scanned and finding counts are recorded without storing values. Categories set to Log only are left unchanged. Categories set to Redact or Block still redact or reject.',
    confirmLabel: 'Switch to Log only',
    danger: false
  };
}
