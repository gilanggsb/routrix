/** Server renders the privacy approval card: node:test cannot load .svelte files by itself. */
import { compile } from 'svelte/compiler';
import { render } from 'svelte/server';
import type { PrivacyApproval } from '../src/features/dashboard/logic/chat.ts';

interface Loaded {
  url?: string;
  format?: string;
  source?: string;
  shortCircuit?: boolean;
}
type Next = (value: string, context: unknown) => Loaded;

// Not literal specifiers: the project has no Node type package.
const moduleSpecifier: string = 'node:module';
const fsSpecifier: string = 'node:fs';
const { registerHooks } = (await import(moduleSpecifier)) as {
  registerHooks(hooks: {
    resolve(specifier: string, context: unknown, next: Next): Loaded;
    load(url: string, context: unknown, next: Next): Loaded;
  }): void;
};
const { readFileSync } = (await import(fsSpecifier)) as {
  readFileSync(url: URL, encoding: string): string;
};

registerHooks({
  resolve(specifier, context, next) {
    // The icon package is large and the card never shows its loading icon.
    if (specifier !== '@lucide/svelte') return next(specifier, context);
    return { url: 'data:text/javascript,export const LoaderCircle = null;', shortCircuit: true };
  },
  load(url, context, next) {
    if (!url.endsWith('.svelte')) return next(url, context);
    const { js } = compile(readFileSync(new URL(url), 'utf8'), { generate: 'server' });
    return { format: 'module', source: js.code, shortCircuit: true };
  }
});

const { default: Card } = await import('../src/features/dashboard/ui/PrivacyApprovalCard.svelte');

/** The card's HTML without hydration comments and with runs of whitespace collapsed. */
export function renderCard(approval: PrivacyApproval): string {
  const { body } = render(Card, { props: { approval, busy: false, onanswer: () => {} } });
  return body.replace(/<!--.*?-->/g, '').replace(/\s+/g, ' ');
}
