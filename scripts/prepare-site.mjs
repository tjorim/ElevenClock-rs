// Copies the shared files the site publishes into the generated site/public/.
import { cp, mkdir, rm, writeFile } from 'node:fs/promises';

const root = new URL('../', import.meta.url);
const publicDir = new URL('site/public/', root);
await rm(publicDir, { recursive: true, force: true });
await mkdir(publicDir, { recursive: true });
await cp(new URL('assets/', root), new URL('assets/', publicDir), { recursive: true });
// Documentation images and samples stay next to their Markdown sources.
await cp(new URL('docs/design/images/', root), new URL('docs/design/images/', publicDir), { recursive: true });
await writeFile(new URL('.nojekyll', publicDir), '');
