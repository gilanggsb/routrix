import type { Page } from '@playwright/test';

export async function safePasswordSubmit(page: Page, value: string) {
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
