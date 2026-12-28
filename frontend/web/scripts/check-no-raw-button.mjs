// Fails when a raw <button element appears in a .svelte file under src.
// Use the shared Button component instead. Only Button.svelte may render <button.
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../src', import.meta.url));
const allowed = new Set(['features/dashboard/components/Button.svelte']);

function* walk(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) yield* walk(full);
    else if (entry.name.endsWith('.svelte')) yield full;
  }
}

const offenders = [];
for (const file of walk(root)) {
  const rel = relative(root, file).split(sep).join('/');
  if (allowed.has(rel)) continue;
  readFileSync(file, 'utf8').split('\n').forEach((line, i) => {
    if (/<button[\s>]/.test(line)) offenders.push(`src/${rel}:${i + 1}`);
  });
}

if (offenders.length > 0) {
  console.error('Raw <button> found. Use <Button> from features/dashboard/components/Button.svelte:');
  for (const o of offenders) console.error(`  ${o}`);
  process.exit(1);
}
