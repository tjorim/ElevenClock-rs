// Addresses that are not a page (any more), and where each one leads. GitHub Pages cannot
// redirect, so scripts/prepare-site.mjs writes a small page at each of them.
import { existsSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { documentRoute, listSources, origin, siteUrl, sourceUrl } from './paths.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));

// Developer documentation outside docs/, with the address it had on the website.
const outside = { 'site/README.md': 'docs/website/', 'CODE_OF_CONDUCT.md': 'docs/code-of-conduct/' };

// The developer documentation: all Markdown under docs/ that is not a page, and `outside`.
// The third-party notices in folders under docs/dependency-notices/ are license texts.
export function developerSources() {
  const found = Object.keys(outside).filter(file => existsSync(root + file));
  for (const file of readdirSync(`${root}docs`, { recursive: true })) {
    const source = `docs/${file.replaceAll('\\', '/')}`;
    if (!source.endsWith('.md') || documentRoute(source) !== undefined) continue;
    if (/^docs\/dependency-notices\/.+\//.test(source)) continue;
    found.push(source);
  }
  return found.sort();
}

const developerRoute = source => outside[source] ?? source.replace(/(\/README)?\.md$/, '/');

// The README was the user guide at docs/guide/. Anchors that the new user guide names
// differently, or that stayed in the README, lead to their new heading.
const guide = {
  to: ['docs/user-guide.md'],
  anchors: {
    use: ['docs/user-guide.md'],
    'getting-help': ['docs/user-guide.md', 'when-something-is-wrong'],
    'uninstall-and-rollback': ['docs/user-guide.md', 'uninstall'],
    'not-supported': ['docs/user-guide.md', 'what-you-need'],
    ...Object.fromEntries(['contributing', 'contributors', 'name', 'ai-assistance', 'code-signing-policy', 'license']
      .map(anchor => [anchor, ['README.md', anchor]])),
  },
};

// Sections that moved to another page, for links to the page they were on.
const inventory = 'docs/inventory.md';
export const movedSections = {
  'docs/managed-deployment.md': Object.fromEntries([
    'optional-central-report-destination', 'set-up-the-drop-box-folder', 'check-it-before-enabling-publication',
    'optional-clock-format-popularity-reporting', 'support-errors-and-warnings', 'snapshot-format-and-compatibility',
    'local-persistence-and-identity-lifecycle', 'aggregation-and-metric-meanings', 'update-progress',
    'generate-an-inventory-summary',
  ].map(anchor => [anchor, [inventory, anchor]])),
};

// The decision records that docs/adr/ held. Each leads to where its content is now: a
// page of the website, else the file on GitHub.
const decision = anchor => ({ to: ['docs/decisions.md', anchor] });
const discovery = decision('adr-0001-and-adr-0002-finding-the-taskbar-clock');
const drawn = decision('adr-0006-and-adr-0007-calendar-and-settings-drawn-by-the-app');
const records = {
  '0001-taskbar-discovery': discovery,
  '0002-same-executable-discovery-helper': discovery,
  '0003-update-checks': { to: ['docs/privacy.md'], anchors: { 'machine-policy': ['docs/privacy.md', 'machine-policy'] } },
  '0004-managed-launcher': {
    ...decision('adr-0004-managed-launcher'),
    anchors: { 'replacing-a-managed-copy-2026-12-24': ['docs/design/managed-launcher.md', 'replacing-a-managed-copy'] },
  },
  '0005-date-time-library': decision('adr-0005-date-library'),
  '0006-calendar-popup': drawn,
  '0007-settings-window': drawn,
};

const pageUrl = ([source, anchor]) => (documentRoute(source) === undefined
  ? sourceUrl(source) : siteUrl(documentRoute(source))) + (anchor ? `#${anchor}` : '');
export const anchorLinks = anchors => Object.entries(anchors ?? {}).map(([from, to]) => [from, pageUrl(to)]);

// Every forwarding address as { route, to, anchors }.
export function forwards() {
  const found = [];
  const add = (route, to, anchors) => found.push({ route, to, anchors: anchorLinks(anchors) });
  for (const route of ['docs/guide/', 'README.md/']) add(route, pageUrl(guide.to), guide.anchors);
  // The Markdown paths, for links written against them.
  for (const source of listSources()) {
    if (source !== 'README.md') add(`${source}/`, pageUrl([source]));
  }
  for (const [name, { to, anchors }] of Object.entries(records)) {
    for (const route of [`docs/adr/${name}/`, `docs/adr/${name}.md/`]) add(route, pageUrl(to), anchors);
  }
  for (const source of developerSources()) {
    for (const route of [developerRoute(source), `${source}/`]) add(route, sourceUrl(source));
  }
  return found;
}

// An anchor or query of the address that was asked for is kept.
const SCRIPT = `<script>{const found=[...document.querySelectorAll('a[data-from]')]
.find(link=>'#'+link.dataset.from===location.hash);
const to=new URL((found||document.querySelector('a[data-to]')).href,location.href);
if(!found){to.hash||=location.hash;to.search||=location.search}location.replace(to)}</script>`;

// scripts/check-site.py reads the links, so it checks every target and anchor.
export function forwardPage({ to, anchors }) {
  const canonical = to.startsWith('/') ? origin + to : to;
  return '<!doctype html><meta charset="utf-8"><title>Redirecting</title>'
    + `<meta http-equiv="refresh" content="0;url=${to}">`
    + `<meta name="robots" content="noindex"><link rel="canonical" href="${canonical}">`
    + `<body data-forward><a data-to href="${to}">Continue to this page</a>`
    + anchors.map(([from, href]) => `<a hidden data-from="${from}" href="${href}"></a>`).join('')
    + SCRIPT;
}
