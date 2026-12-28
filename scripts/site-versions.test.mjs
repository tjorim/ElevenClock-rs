import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';
import { decorate, forwardingPage, layout, patchBase, selectReleases, versionsPage } from '../site/lib/versions.mjs';
import { runInBrowser } from './headless-browser.mjs';

const release = (tag_name, extra = {}) => ({ tag_name, draft: false, prerelease: false, ...extra });
const versions = layout(selectReleases([release('v0.5.0'), release('v0.6.0')]));
const [latest, older, next] = versions;
const pages = new Map([
  ['', new Set(['index.html', 'design/index.html', 'docs/index.html', '404.html'])],
  ['0.5.0/', new Set(['index.html', 'docs/index.html', '404.html'])],
  ['next/', new Set(['index.html', 'design/index.html', 'docs/index.html', '404.html'])],
]);
const page = (body = '', head = '') => '<!DOCTYPE html><html><head><meta charset="utf-8">'
  + `<link rel="canonical" href="https://tjorim.github.io/ElevenClock-rs/x/">${head}</head><body>`
  + `<header class="bar"><nav><a class="brand" href="/x/"><img src="/x.svg"> ElevenClock-rs</a></nav></header>${body}</body></html>`;
const add = (current, file, html = page()) => decorate(html, { file, current, versions, pages });

test('only published vX.Y.Z releases from 0.5.0 on are built, newest first', () => {
  const found = selectReleases([
    release('v0.5.0'), release('v0.10.0'), release('v0.9.1'), release('v0.4.0'),
    release('v1.0.0', { draft: true }), release('v1.1.0', { prerelease: true }),
    release('v1.2.0-rc1'), release('1.3.0'), release('v01.0.0'), release('v1.0.0; rm -rf /'),
    release('v1.0.0\n'), { draft: false, prerelease: false },
  ]);
  assert.deepEqual(found.map(entry => entry.version), ['0.10.0', '0.9.1', '0.5.0']);
});

test('the latest release is at the main address, older ones and Next below it', () => {
  assert.deepEqual(versions, [
    { version: '0.6.0', path: '' }, { version: '0.5.0', path: '0.5.0/' }, { version: null, path: 'next/' },
  ]);
});

test('an old release gets an adjustable base, and a changed file is reported', () => {
  const line = "export const base = '/ElevenClock-rs/';";
  assert.equal(patchBase(`// a\n${line}\nrest\n`),
    "// a\nexport const base = process.env.SITE_BASE || '/ElevenClock-rs/';\nrest\n");
  const current = readFileSync(new URL('../site/lib/paths.mjs', import.meta.url), 'utf8');
  assert.equal(patchBase(current), current);
  assert.throws(() => patchBase("export const base = '/other/';\n"), /expected line/);
  assert.throws(() => patchBase(`${line}\n${line}\n`), /expected line/);
});

test('the selector keeps the page where the other version has it', () => {
  const html = add(latest, 'design/index.html');
  assert.match(html, /href="\/ElevenClock-rs\/next\/design\/" data-carry="same">Next/);
  assert.match(html, /href="\/ElevenClock-rs\/0\.5\.0\/" data-carry="home">0\.5\.0</);
  assert.match(html, /href="\/ElevenClock-rs\/design\/" data-carry="same" aria-current="true">0\.6\.0 \(latest release\)/);
  // Without JavaScript it is a plain link to the list.
  assert.match(html, /<a class="versions-plain" href="\/ElevenClock-rs\/versions\/">Version 0\.6\.0<\/a><details[^>]* hidden>/);
  // The one not-found page served is the latest one, for any address.
  assert.doesNotMatch(add(latest, '404.html'), /404/);
});

test('older versions and Next have a notice and ask to be skipped, the latest does not', () => {
  assert.doesNotMatch(add(latest, 'docs/index.html'), /version-note|noindex/);
  assert.match(add(latest, 'docs/index.html'), /rel="canonical"/);
  for (const current of [older, next]) {
    const html = add(current, 'docs/index.html');
    assert.match(html, /<aside class="version-note"/);
    assert.match(html, /href="\/ElevenClock-rs\/docs\/" data-carry="same">Go to the latest release, 0\.6\.0</);
    assert.match(html, /<meta name="robots" content="noindex">/);
    assert.doesNotMatch(html, /rel="canonical"/);
  }
  assert.throws(() => add(older, 'docs/index.html', '<head><meta charset="utf-8"></head>'), /header/);
});

test('full addresses stay in the version, share links keep the main address', () => {
  const main = 'https://tjorim.github.io/ElevenClock-rs/';
  const link = (url, text = 'x') => `<a href="${url}">${text}</a>`;
  const html = add(older, 'docs/index.html', page([
    link(`${main}docs/#a`), link(`${main}#try`), link(`${main}design/`),
    link(`${main}#template=1&amp;font=9`), link(main, main),
  ].join('')));
  assert.ok(html.includes('href="/ElevenClock-rs/0.5.0/docs/#a"'));
  assert.ok(html.includes('href="/ElevenClock-rs/0.5.0/#try"'));
  assert.ok(html.includes(link(`${main}design/`)), 'a page the version lacks');
  assert.ok(html.includes(link(`${main}#template=1&amp;font=9`)));
  assert.ok(html.includes(link(main, main)));
});

test('redirect pages keep the query and fragment', () => {
  const stub = '<!doctype html><meta http-equiv="refresh" content="0;url=/ElevenClock-rs/docs/">';
  assert.match(add(latest, 'docs/README.md/index.html', stub), /content="0;url=\/ElevenClock-rs\/docs\/"><script>.*location\.replace/);
  const forward = forwardingPage('docs/index.html');
  assert.match(forward, /content="0;url=\/ElevenClock-rs\/docs\/"><script>.*to\.hash\|\|=location\.hash/);
  assert.match(forward, /noindex/);
  assert.match(forwardingPage('design/index.html', 'next/'), /content="0;url=\/ElevenClock-rs\/next\/design\/"/);
  // A release may bring forwarding pages of its own, which keep the address already.
  const own = '<!doctype html><meta charset="utf-8"><title>Redirecting</title>'
    + '<meta http-equiv="refresh" content="0;url=/ElevenClock-rs/0.5.0/docs/">'
    + '<meta name="robots" content="noindex">'
    + '<body data-forward><a data-to href="/ElevenClock-rs/0.5.0/docs/">Continue</a>';
  assert.equal(add(older, 'docs/guide/index.html', own), own.replace(/<link rel="canonical"[^>]*>/, ''));
  assert.equal(add(latest, 'docs/guide/index.html', own), own);
});

test('the list of versions is a page of the latest release', () => {
  const shell = page('<main id="main"><h1>404</h1></main>', '<title>Page not found</title>');
  const html = versionsPage(shell, versions);
  assert.match(html, /<title>Website versions/);
  assert.match(html, /href="\/ElevenClock-rs\/0\.5\.0\/" data-carry="home">Version 0\.5\.0</);
  assert.match(html, /href="\/ElevenClock-rs\/next\/"/);
  assert.doesNotMatch(html, /404/);
});

test('the menu replaces the link, carries the address and closes with Escape', t => {
  const script = JSON.stringify(pathToFileURL(resolve('site/versions/selector.js')).href);
  const markup = add(latest, 'design/index.html').match(/<div class="versions">.*?<\/details><\/div>/)[0];
  const dom = runInBrowser(t, `${markup}<script>
    const script = document.createElement('script');
    script.src = ${script};
    script.onload = () => {
      const find = text => document.querySelector(text);
      const follow = path => {
        const link = find('a[data-carry][href^="/ElevenClock-rs/' + path + '"]');
        link.focus();
        return link.getAttribute('href');
      };
      const menu = find('details');
      const result = [find('.versions-plain').hidden, menu.hidden];
      menu.open = true;
      location.hash = '#anchor';
      result.push(follow('next/design/'), follow('0.5.0/'));
      location.hash = '#template=1&format=x';
      result.push(follow('next/design/'), follow('0.5.0/'));
      find('a[data-carry]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      result.push(menu.open, document.activeElement === find('summary'));
      document.body.setAttribute('data-result', JSON.stringify(result));
    };
    document.body.append(script);
  </script>`);
  if (!dom) return;
  const result = JSON.parse(dom.match(/data-result="([^"]*)"/)[1].replaceAll('&quot;', '"').replaceAll('&amp;', '&'));
  assert.deepEqual(result, [
    true, false,
    '/ElevenClock-rs/next/design/#anchor', '/ElevenClock-rs/0.5.0/',
    '/ElevenClock-rs/next/design/#template=1&format=x', '/ElevenClock-rs/0.5.0/#template=1&format=x',
    false, true,
  ]);
});
