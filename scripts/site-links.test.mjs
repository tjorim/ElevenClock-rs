import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { documentRoute, listSources, rewriteUrl } from '../site/lib/paths.mjs';
import { describe } from '../site/lib/describe.mjs';
import { developerIndex, navigation, titles } from '../site/lib/nav.mjs';
import { developerSources, forwardPage, forwards } from '../site/lib/moved.mjs';
import { runInBrowser } from './headless-browser.mjs';
import remarkLinks from '../site/lib/remark-links.mjs';

const base = '/ElevenClock-rs/';
const root = fileURLToPath(new URL('../', import.meta.url));
const read = file => readFileSync(path.join(root, file), 'utf8');

test('the pages for users and administrators have routes, the README is About', () => {
  assert.equal(documentRoute('docs/README.md'), 'docs/');
  assert.equal(documentRoute('docs/migration.md'), 'docs/migration/');
  assert.equal(documentRoute('README.md'), 'docs/about/');
  assert.equal(documentRoute('crates/clock-core/FORMAT.md'), 'docs/format/');
});

test('developer documentation and other Markdown are not published', () => {
  for (const source of ['docs/design/settings.md', 'docs/design/discovery.md', 'docs/decisions.md', 'docs/developers.md',
    'docs/dependency-notices/README.md', 'site/README.md', 'CODE_OF_CONDUCT.md', 'CONTRIBUTING.md', 'assets/README.md']) {
    assert.equal(documentRoute(source), undefined, source);
  }
});

const menu = navigation.flatMap(([, pages]) => pages.map(([source]) => source));

test('every published page is in the documentation navigation', () => {
  const offMenu = Object.keys(titles);
  assert.deepEqual([...menu].sort(), listSources().filter(source => !offMenu.includes(source)));
});

test('the navigation has users first and no developer page', () => {
  assert.deepEqual(navigation.map(([group]) => group), ['Using the app', 'For administrators']);
  const developer = developerSources();
  for (const source of [...menu, ...listSources()]) {
    assert.ok(!developer.includes(source), source);
    assert.doesNotMatch(source, /^docs\/(design\/|decisions)|contributing|releasing|dependenc|licensing|product-name|^site\//);
  }
});

test('every developer page is in the developer index', () => {
  const index = read(developerIndex);
  const linked = new Set([...index.matchAll(/\]\(([^)#]+)/g)]
    .map(([, url]) => path.posix.join(path.posix.dirname(developerIndex), url)));
  // FORMAT.md is a page of the website as well; the index itself needs no link.
  for (const source of developerSources().filter(source => source !== developerIndex)) {
    assert.ok(linked.has(source), `${source} is neither a page of the website nor in ${developerIndex}`);
  }
});

test('every address the website had is still made', () => {
  const app = ['404.html', 'index.html', 'design/index.html', 'theme-editor/index.html'];
  const made = new Set([...app,
    ...[...listSources().map(documentRoute), ...forwards().map(forward => forward.route)]
      .map(route => `${route}index.html`)]);
  const kept = read('scripts/site-addresses.txt').split('\n').filter(line => line && !line.startsWith('#'));
  assert.ok(kept.length > 60);
  assert.deepEqual(kept.filter(address => !made.has(address)), []);
});

test('forwarding addresses lead to a page or to the file on GitHub', () => {
  const to = new Map(forwards().map(forward => [forward.route, forward]));
  assert.equal(to.size, forwards().length, 'one forward per address');
  assert.ok(listSources().every(source => !to.has(documentRoute(source))), 'no forward over a page');
  const github = 'https://github.com/tjorim/ElevenClock-rs/blob/main/';
  assert.equal(to.get('docs/design/settings/').to, `${github}docs/design/settings.md`);
  assert.equal(to.get('docs/design/settings.md/').to, `${github}docs/design/settings.md`);
  assert.equal(to.get('docs/website/').to, `${github}site/README.md`);
  assert.equal(to.get('docs/dependency-notices/').to, `${github}docs/dependency-notices/README.md`);
  assert.equal(to.get('docs/migration.md/').to, `${base}docs/migration/`);
  const guide = to.get('docs/guide/');
  assert.equal(guide.to, `${base}docs/user-guide/`);
  assert.equal(new Map(guide.anchors).get('code-signing-policy'), `${base}docs/about/#code-signing-policy`);
  const html = forwardPage(guide);
  assert.match(html, /<meta http-equiv="refresh" content="0;url=\/ElevenClock-rs\/docs\/user-guide\/">/);
  assert.match(html, /data-from="uninstall-and-rollback" href="\/ElevenClock-rs\/docs\/user-guide\/#uninstall"/);
});

test('the old decision records lead to where their content is', () => {
  const to = new Map(forwards().map(forward => [forward.route, forward]));
  const github = 'https://github.com/tjorim/ElevenClock-rs/blob/main/docs/';
  assert.equal(to.get('docs/adr/0002-same-executable-discovery-helper/').to,
    `${github}decisions.md#adr-0001-and-adr-0002-finding-the-taskbar-clock`);
  const updates = to.get('docs/adr/0003-update-checks.md/');
  assert.equal(updates.to, `${base}docs/privacy/`);
  assert.equal(new Map(updates.anchors).get('machine-policy'), `${base}docs/privacy/#machine-policy`);
  assert.equal(new Map(to.get('docs/adr/0004-managed-launcher/').anchors).get('replacing-a-managed-copy-2026-12-24'),
    `${github}design/managed-launcher.md#replacing-a-managed-copy`);
});

test('a forwarding page keeps an anchor, or follows where it moved', t => {
  const guide = forwards().find(forward => forward.route === 'docs/guide/');
  const script = forwardPage(guide).split('<script>')[1].split('</script>')[0].replace('location.replace(to)', 'seen.push(to.hash)');
  const links = [['data-to', guide.to], ...guide.anchors];
  const dom = runInBrowser(t, `${links.map(([from, href]) => from === 'data-to'
    ? `<a data-to href="https://example.test${href}"></a>` : `<a data-from="${from}" href="https://example.test${href}"></a>`).join('')}<script>
    const seen = [];
    for (const hash of ['install', 'uninstall-and-rollback', 'use']) {
      history.replaceState(null, '', '#' + hash);
      ${script}
    }
    document.body.setAttribute('data-result', seen.join(','));
  </script>`);
  if (dom) assert.match(dom, /data-result="#install,#uninstall,"/);
});

// The slugs GitHub and the website give headings.
function headings(markdown) {
  const seen = new Map();
  const found = new Set();
  for (const [, title] of markdown.replace(/^```[\s\S]*?^```/gm, '').matchAll(/^#{1,6} (.+)$/gm)) {
    const slug = title.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').trim().toLowerCase()
      .replace(/[^\p{L}\p{N}\p{M} _-]/gu, '').replace(/ /g, '-');
    const count = seen.get(slug) ?? 0;
    seen.set(slug, count + 1);
    found.add(count ? `${slug}-${count}` : slug);
  }
  return found;
}

test('relative links and anchors in the documentation resolve', () => {
  // The website build checks its own pages; this covers the files read on GitHub.
  const broken = [];
  for (const source of new Set([...listSources(), ...developerSources(), 'CONTRIBUTING.md', 'AGENTS.md'])) {
    for (const [, url] of read(source).replace(/^```[\s\S]*?^```/gm, '').replace(/`[^`\n]*`/g, '`')
      .matchAll(/\]\(([^)\s]+)\)/g)) {
      if (/^[a-z][a-z\d+.-]*:/i.test(url)) continue;
      const [target, anchor] = url.split('#');
      const file = target ? path.posix.join(path.posix.dirname(source), target) : source;
      if (!existsSync(path.join(root, file))) broken.push(`${source}: ${url}`);
      else if (anchor && file.endsWith('.md') && !headings(read(file)).has(anchor)) broken.push(`${source}: ${url}`);
    }
  }
  assert.deepEqual(broken, []);
});

test('page descriptions are the first prose paragraph as plain text', () => {
  const markdown = '# Title\n\n![badge](x.svg)\n\n> note\n\nA [guide](a.md) with `code` and **bold**\ntext.\n\nSecond paragraph.';
  assert.equal(describe(markdown, 'fallback'), 'A guide with code and bold text.');
  assert.equal(describe('# Only a title\n\n- item', 'fallback'), 'fallback');
  assert.equal(describe('<!<!-- x -->--\n\nHi', 'fallback'), 'Hi');
  assert.equal(describe('<!-- a\n\nb -->\n\nReal text', 'fallback'), 'Real text');
  const long = describe(`${'word '.repeat(60)}end`, 'fallback');
  assert.ok(long.length <= 160 && long.endsWith('…'));
});

test('source-relative links retain fragments and query strings under the base', () => {
  assert.equal(rewriteUrl('migration.md#going-back', 'docs/README.md'), `${base}docs/migration/#going-back`);
  assert.equal(rewriteUrl('../README.md#code-signing-policy', 'docs/README.md'), `${base}docs/about/#code-signing-policy`);
  assert.equal(rewriteUrl('../crates/clock-core/FORMAT.md', 'docs/user-guide.md'), `${base}docs/format/`);
  assert.equal(rewriteUrl('docs/migration.md?from=readme#x', 'README.md'), `${base}docs/migration/?from=readme#x`);
});

test('links to developer documentation lead to GitHub', () => {
  const github = 'https://github.com/tjorim/ElevenClock-rs';
  assert.equal(rewriteUrl('design/startup.md#known-limits', 'docs/inventory.md'), `${github}/blob/main/docs/design/startup.md#known-limits`);
  assert.equal(rewriteUrl('dependency-notices', 'docs/README.md'), `${github}/tree/main/docs/dependency-notices`);
  assert.equal(rewriteUrl('docs/developers.md', 'README.md'), `${github}/blob/main/docs/developers.md`);
});

test('images and downloads use the prefixed static assets', () => {
  assert.equal(rewriteUrl('design/images/settings/clock.png', 'docs/whats-new.md'), `${base}docs/design/images/settings/clock.png`);
  assert.equal(rewriteUrl('design/images/diagnostics/sample-report.txt', 'docs/inventory.md'), `${base}docs/design/images/diagnostics/sample-report.txt`);
  assert.equal(rewriteUrl('assets/icon.png', 'README.md'), `${base}assets/icon.png`);
  assert.equal(rewriteUrl('../assets/icon.svg', 'docs/README.md'), `${base}assets/icon.svg`);
});

test('other repository files link to GitHub', () => {
  assert.equal(rewriteUrl('../LICENSE', 'docs/README.md'), 'https://github.com/tjorim/ElevenClock-rs/blob/main/LICENSE');
  assert.equal(rewriteUrl('../scripts/', 'docs/README.md'), 'https://github.com/tjorim/ElevenClock-rs/tree/main/scripts');
  assert.equal(rewriteUrl('../scripts/rust-release.py', 'docs/inventory.md'), 'https://github.com/tjorim/ElevenClock-rs/blob/main/scripts/rust-release.py');
});

test('external, mail and same-page links remain intact', () => {
  for (const url of ['https://example.com/page.md', 'mailto:someone@example.com', '#setup', '//example.com/image.png']) {
    assert.equal(rewriteUrl(url, 'docs/README.md'), url);
  }
});

test('Remark handles direct links, images and reference definitions', () => {
  const nodes = ['link', 'image', 'definition'].map(type => ({ type, url: '../assets/icon.svg' }));
  remarkLinks()({ children: nodes }, { path: fileURLToPath(new URL('../docs/README.md', import.meta.url)) });
  for (const node of nodes) assert.equal(node.url, `${base}assets/icon.svg`);
});
