import type { Page } from '@playwright/test';

export async function safePasswordSubmit(page: Page, value: string) {
  // The prerendered login form has no submit handler until the client
  // hydrates, and requestSubmit() would then fall back to a native GET that
  // puts the password in the URL. The Sign in button stays disabled until
  // the form has hydrated and finished its session check, so wait for it.
  await page.locator('form button[type="submit"]:enabled').waitFor();
  try {
    await page.evaluate((candidate) => {
      const input = document.querySelector<HTMLInputElement>('input[name="password"]');
      const form = input?.form;
      if (input === null || input === undefined || form === null || form === undefined) throw new Error('missing form');
      input.value = candidate;
      input.dispatchEvent(new Event('input', { bubbles: true }));
      form.requestSubmit();
    }, value);
  } catch {
    throw new Error('safe login submission failed');
  }
}
