import { changePassword, type ChangePasswordResult } from '../services/auth-api.ts';

export const DEFAULT_PASSWORD = 'routrix-password';

const MIN_PASSWORD_BYTES = 8;
const MAX_PASSWORD_BYTES = 4096;

export interface PasswordChangeInput {
  current: string;
  next: string;
  confirm: string;
}

/** Returns the first validation error, or an empty string. */
export function validatePasswordChange(current: string, next: string, confirm: string): string {
  if (current === '') return 'Enter your current password.';
  const bytes = new TextEncoder().encode(next).length;
  if (bytes < MIN_PASSWORD_BYTES || bytes > MAX_PASSWORD_BYTES) {
    return 'New password must be 8 to 4096 bytes.';
  }
  if (next !== confirm) return 'New password and confirmation do not match.';
  return '';
}

export async function submitPasswordChange(
  input: PasswordChangeInput,
  change: typeof changePassword = changePassword
): Promise<ChangePasswordResult> {
  const error = validatePasswordChange(input.current, input.next, input.confirm);
  if (error) return { ok: false, error };
  return change(input.current, input.next);
}
