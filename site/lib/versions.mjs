// The rules of the versioned website, without I/O; scripts/build-versions.mjs does the rest.
// Everything added to a built page is added here, to the HTML, the same way for every
// version: a release is built from its tag, whose sources know nothing of other versions.
import { mainBase, origin } from './paths.mjs';

export const FIRST_VERSION = '0.5.0';
const TAG = /^v(0|[1-9]\d{0,5})\.(0|[1-9]\d{0,5})\.(0|[1-9]\d{0,5})$/;

const compare = (a, b) => {
  const [x, y] = [a, b].map(version => version.split('.').map(Number));
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
};

// The releases to publish, newest first. Takes `{ tag_name, draft, prerelease }` as the
// GitHub API lists them; `ref` overrides where a release is built from, for local trials.
export function selectReleases(releases) {
  const found = new Map();
  for (const { tag_name: tag, draft, prerelease, ref } of releases) {
    if (draft || prerelease || typeof tag !== 'string' || !TAG.test(tag)) continue;
    const version = tag.slice(1);
    if (compare(version, FIRST_VERSION) >= 0) found.set(version, { version, tag, ref });
  }
  return [...found.values()].sort((a, b) => compare(b.version, a.version));
}

// Where each version is published, relative to the main address.
export const layout = releases => [
  ...releases.map((release, index) => ({ version: release.version, path: index ? `${release.version}/` : '' })),
  { version: null, path: 'next/' },
];

// Releases made before SITE_BASE have the base written out in site/lib/paths.mjs.
export function patchBase(source) {
  if (source.includes('process.env.SITE_BASE')) return source;
  const line = /^export const base = '\/ElevenClock-rs\/';$/gm;
  if (source.match(line)?.length !== 1) {
    throw Error('Cannot set the base address: site/lib/paths.mjs does not have the expected line.');
  }
  return source.replace(line, `export const base = process.env.SITE_BASE || '${mainBase}';`);
}

const route = file => file.replace(/(^|\/)index\.html$/, '$1');
const name = version => version.version ?? 'Next';

// The page of `target` that goes with `file`: the same one, or its home page.
function counterpart(file, target, pages) {
  const same = file !== '404.html' && pages.get(target.path).has(file);
  return { href: mainBase + target.path + (same ? route(file) : ''), carry: same ? 'same' : 'home' };
}

const versionLink = ({ href, carry }, text, attributes = '') =>
  `<a href="${href}" data-carry="${carry}"${attributes}>${text}</a>`;

function selector(file, current, versions, pages) {
  const all = `${mainBase}versions/`;
  const label = current.version ? `Version ${current.version}` : 'Next version';
  const items = versions.map(version => {
    const text = version.version === null ? 'Next (not released yet)'
      : version.path ? version.version : `${version.version} (latest release)`;
    const mark = version === current ? ' aria-current="true"' : '';
    return `<li>${versionLink(counterpart(file, version, pages), text, mark)}</li>`;
  }).join('');
  // Without JavaScript only the plain link shows; selector.js swaps it for the menu.
  return `<div class="versions"><a class="versions-plain" href="${all}">${label}</a>`
    + `<details class="versions-menu" hidden><summary>${label}</summary>`
    + `<ul>${items}<li><a href="${all}">All versions</a></li></ul></details></div>`;
}

function notice(file, current, versions, pages) {
  const latest = versions[0];
  const what = current.version
    ? `This is the website of version ${current.version}, an older release.`
    : 'This website describes the next version, which is not released yet.';
  return `<aside class="version-note" aria-label="Version notice"><p>${what} `
    + `${versionLink(counterpart(file, latest, pages), `Go to the latest release, ${name(latest)}`)}.</p></aside>`;
}

// Pages sometimes name the website by its full address. Within an older version or Next,
// such a link goes to that version's page. Template links, and links whose text is the
// address itself, keep the main address.
function ownLinks(html, current, pages) {
  const main = origin + mainBase;
  return html.replace(/(<a\b[^>]*?\shref=")([^"]*)("[^>]*>)([\s\S]*?)<\/a>/g, (link, before, url, after, text) => {
    if (!url.startsWith(main)) return link;
    const rest = url.slice(main.length);
    if (rest.startsWith('#template=') || text === url) return link;
    const file = rest.split(/[?#]/)[0];
    const has = pages.get(current.path);
    if (!has.has(file.endsWith('/') || !file ? `${file}index.html` : file)) return link;
    return `${before}${mainBase}${current.path}${rest}${after}${text}</a>`;
  });
}

// A meta refresh drops the query and fragment of the address that was asked for.
const KEEP_ADDRESS = '<script>{const to=new URL(document.querySelector(\'meta[http-equiv="refresh"]\')'
  + '.content.split(/url=/i)[1],location.href);to.search||=location.search;to.hash||=location.hash;'
  + 'location.replace(to)}</script>';

const insert = (html, pattern, replace, what, file) => {
  if (!pattern.test(html)) throw Error(`${file}: no ${what} to add the version ${what === '</head>' ? 'files' : 'parts'} to`);
  return html.replace(pattern, replace);
};

// Adds the selector, and for older versions and Next the notice and noindex, to one
// built page. `file` is its path inside the version; `pages` maps a version's path to
// the set of its HTML files.
export function decorate(html, { file, current, versions, pages }) {
  const older = current !== versions[0];
  const refresh = /<meta http-equiv="refresh"[^>]*>/i;
  const redirect = refresh.test(html);
  if (older) {
    html = ownLinks(html, current, pages).replace(/<link rel="canonical"[^>]*>/g, '');
    if (!/<meta name="robots" content="noindex">/.test(html)) {
      html = insert(html, /<meta charset="utf-8">/i, '$&<meta name="robots" content="noindex">', 'charset', file);
    }
  }
  // Releases before 0.6.0 have Astro's redirect pages; later ones keep the address themselves.
  if (redirect && !html.includes('data-forward')) html = html.replace(refresh, meta => meta + KEEP_ADDRESS);
  // Redirect pages have no layout to add to.
  if (redirect && !html.includes('</head>')) return html;
  const assets = `<link rel="stylesheet" href="${mainBase}versions/selector.css">`
    + `<script src="${mainBase}versions/selector.js" defer></script>`;
  html = insert(html, /<\/head>/, () => `${assets}</head>`, '</head>', file);
  html = insert(html, /<a class="brand"[^>]*>[\s\S]*?<\/a>/,
    brand => brand + selector(file, current, versions, pages), 'header', file);
  if (older) html = insert(html, /<header\b/, tag => notice(file, current, versions, pages) + tag, 'header', file);
  return html;
}

// The small page that leads to the same page of the version at `path`: from the latest
// release's own address to the main one, and from there to Next for pages only it has.
export function forwardingPage(file, path = '') {
  const target = mainBase + path + route(file);
  return '<!doctype html><meta charset="utf-8"><title>Redirecting</title>'
    + `<meta http-equiv="refresh" content="0;url=${target}">${KEEP_ADDRESS}`
    + `<meta name="robots" content="noindex"><link rel="canonical" href="${origin}${target}">`
    + `<a href="${target}">Continue to this page</a>`;
}

// The list of versions, in the shell of the latest release's not-found page.
export function versionsPage(shell, versions) {
  const items = versions.map(version => {
    const text = version.version === null ? 'Next: not released yet'
      : version.path ? `Version ${version.version}` : `Version ${version.version}: the latest release`;
    return `<li>${versionLink({ href: mainBase + version.path, carry: 'home' }, text)}</li>`;
  }).join('');
  const title = 'Website versions · ElevenClock-rs';
  let html = insert(shell, /<main\b[\s\S]*<\/main>/, () => '<main id="main" tabindex="-1" class="version-list">'
    + '<h1>Website versions</h1><p>Each release has its own pages. Choose the version you use.</p>'
    + `<ul>${items}</ul></main>`, 'main', 'versions page');
  html = html.replace(/<title>[\s\S]*?<\/title>/, `<title>${title}</title>`)
    .replace(/(<meta property="og:title" content=")[^"]*/, `$1${title}`);
  return html;
}
