// Kept independent of Astro so config, Markdown transforms and tests share routing.
import { existsSync, readdirSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// The main address. The versioned build (scripts/build-versions.mjs) publishes other
// versions under it and gives each its own base in SITE_BASE.
export const mainBase = '/ElevenClock-rs/';
export const base = process.env.SITE_BASE || mainBase;
export const origin = 'https://tjorim.github.io';
export const repository = 'https://github.com/tjorim/ElevenClock-rs';
export const siteUrl = (route = '') => base + route.replace(/^\/+/, '');

// The Git ref that links to repository files lead to: the tag of a release, or main.
// scripts/build-versions.mjs sets it in SITE_REF.
export const ref = process.env.SITE_REF || 'main';
export const sourceUrl = (file, kind = 'blob') => `${repository}/${kind}/${ref}/${file}`;

const root = fileURLToPath(new URL('../../', import.meta.url));

// The pages of the website, for people who use the app and for administrators, and the
// README as the page about the project. All other Markdown is for developers and is read
// on GitHub, so a new file is not published until it is added here.
const published = {
  'README.md': 'docs/about/',
  'crates/clock-core/FORMAT.md': 'docs/format/',
  'docs/README.md': 'docs/',
  'docs/user-guide.md': 'docs/user-guide/',
  'docs/calendar-themes.md': 'docs/calendar-themes/',
  'docs/migration.md': 'docs/migration/',
  'docs/whats-new.md': 'docs/whats-new/',
  'docs/privacy.md': 'docs/privacy/',
  'docs/choosing-a-package.md': 'docs/choosing-a-package/',
  'docs/installer-deployment.md': 'docs/installer-deployment/',
  'docs/managed-deployment.md': 'docs/managed-deployment/',
  'docs/inventory.md': 'docs/inventory/',
  'docs/tested-configurations.md': 'docs/tested-configurations/',
};

// The route a repository Markdown file is published at, or undefined if it is not published.
export const documentRoute = source => Object.hasOwn(published, source) ? published[source] : undefined;

export const publishedSources = (sources) => sources.filter(source => documentRoute(source) !== undefined);

// Images and samples kept next to the documentation are copied by scripts/prepare-site.mjs.
const isStatic = target => target.startsWith('assets/') || /^docs\/design\/images\//.test(target);

// Resolve relative URLs from the Markdown source, never from its published URL.
export function rewriteUrl(url, source) {
  if (!url || /^(?:[a-z][a-z\d+.-]*:|\/\/|#)/i.test(url)) return url;
  const [, pathname, suffix = ''] = url.match(/^([^?#]*)(.*)$/);
  if (!pathname) return url;
  const target = path.posix.normalize(pathname.startsWith('/')
    ? pathname.slice(1) : path.posix.join(path.posix.dirname(source), pathname)).replace(/\/$/, '');
  const file = path.join(root, target);
  const kind = existsSync(file) && statSync(file).isDirectory() ? 'tree' : 'blob';
  // A folder links to its README page when it has one.
  const route = documentRoute(target) ?? (kind === 'tree' ? documentRoute(`${target}/README.md`) : undefined);
  if (route !== undefined) return siteUrl(route) + suffix;
  if (kind === 'blob' && isStatic(target)) return siteUrl(target) + suffix;
  // Other repository files and folders remain available from their source.
  return sourceUrl(target, kind) + suffix;
}

// Every published Markdown source in the working tree, as repository-relative paths.
export const listSources = () => Object.keys(published).filter(file => existsSync(path.join(root, file))).sort();

// The developer documentation, read on GitHub only: all Markdown under docs/ that is not a
// page, and `outside`. The folders under docs/dependency-notices/ hold license texts.
const outside = ['site/README.md', 'CODE_OF_CONDUCT.md'];
export function developerSources() {
  const found = outside.filter(file => existsSync(path.join(root, file)));
  for (const file of readdirSync(path.join(root, 'docs'), { recursive: true })) {
    const source = `docs/${file.replaceAll('\\', '/')}`;
    if (!source.endsWith('.md') || documentRoute(source) !== undefined) continue;
    if (/^docs\/dependency-notices\/.+\//.test(source)) continue;
    found.push(source);
  }
  return found.sort();
}
