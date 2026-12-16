// Computes SHA-256 hashes for the CSP and writes them to
// build/csp-hashes.json, which the Rust server reads. The CSP then needs no
// 'unsafe-inline'. The script hashes change on every build (the bootstrap
// script embeds a version), so they must never be hardcoded.
//  - scriptHashes: every inline <script> in the prerendered HTML (script-src).
//  - styleAttrHashes: the fixed style attribute of SvelteKit's own
//    #svelte-announcer element (style-src-attr with 'unsafe-hashes'). Kit
//    renders it from its client code and offers no option to avoid it.
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const buildDir = join(dirname(fileURLToPath(import.meta.url)), '..', 'build');
const OUTPUT = 'csp-hashes.json';

function filesWithExtension(dir, extension) {
  const found = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) found.push(...filesWithExtension(path, extension));
    else if (entry.name.endsWith(extension)) found.push(path);
  }
  return found;
}

const sha256 = (text) => `sha256-${createHash('sha256').update(text).digest('base64')}`;

const scriptHashes = new Set();
const inlineScript = /<script(?![^>]*\ssrc=)[^>]*>([\s\S]*?)<\/script>/gi;
for (const file of filesWithExtension(buildDir, '.html')) {
  const html = readFileSync(file, 'utf8');
  for (const match of html.matchAll(inlineScript)) {
    if (match[1].trim() !== '') scriptHashes.add(sha256(match[1]));
  }
}

const styleAttrHashes = new Set();
const announcerStyle = /id="svelte-announcer"[^>]*?\sstyle="([^"]*)"/;
for (const file of filesWithExtension(join(buildDir, '_app'), '.js')) {
  const match = readFileSync(file, 'utf8').match(announcerStyle);
  if (match) styleAttrHashes.add(sha256(match[1]));
}

if (scriptHashes.size === 0) {
  throw new Error('no inline scripts found in build output; refusing to write an empty CSP hash list');
}
const output = {
  scriptHashes: [...scriptHashes].sort(),
  styleAttrHashes: [...styleAttrHashes].sort()
};
writeFileSync(join(buildDir, OUTPUT), `${JSON.stringify(output, null, 2)}\n`);
console.log(
  `wrote ${scriptHashes.size} script and ${styleAttrHashes.size} style attribute hash(es) to build/${OUTPUT}`
);
