#!/usr/bin/env node
// Builds the published website into _site: the latest release at the main address,
// older releases under X.Y.Z/ and the current checkout under next/.
//
//   node scripts/build-versions.mjs --releases v0.5.0 [vX.Y.Z[=<commit>] ...]
//   node scripts/build-versions.mjs --releases-json <file from the GitHub releases API>
//
// Each release is built in a temporary copy of its tag with its own lockfile and tools.
// Any failure leaves no _site behind, so nothing incomplete can be published.
import { spawn } from 'node:child_process';
import { cp, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { decorate, forwardingPage, layout, patchBase, selectReleases, versionsPage } from '../site/lib/versions.mjs';
import { mainBase } from '../site/lib/paths.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const output = path.join(root, '_site');
const PARALLEL = 2;

async function readReleases([option, ...values]) {
  if (option === '--releases-json' && values.length === 1) {
    // `gh api --paginate --slurp` gives an array of pages.
    return JSON.parse(await readFile(values[0], 'utf8')).flat();
  }
  if (option === '--releases' && values.length) {
    return values.map(value => {
      const [tag_name, ref] = value.split('=');
      return { tag_name, ref };
    });
  }
  throw Error('Usage: build-versions.mjs --releases vX.Y.Z[=<commit>] ... | --releases-json <file>');
}

// Runs a program without a shell and returns its output; shows it when it fails.
function run(command, args, cwd, env = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { cwd, env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
    let log = '';
    child.stdout.on('data', data => { log += data; });
    child.stderr.on('data', data => { log += data; });
    child.on('error', reject);
    child.on('close', code => code === 0 ? resolve(log)
      : reject(Error(`${command} ${args.join(' ')} failed in ${cwd} (${code}):\n${log}`)));
  });
}

// `ref` is where the build's links to repository files lead.
async function installAndBuild(directory, base, ref) {
  await run('pnpm', ['install', '--frozen-lockfile'], directory);
  await run('pnpm', ['run', 'build'], directory,
    { SITE_BASE: base, SITE_REF: ref, ASTRO_TELEMETRY_DISABLED: '1' });
}

async function buildRelease(release, version, work) {
  const directory = path.join(work, `source-${release.version}`);
  const archive = `${directory}.tar`;
  await mkdir(directory);
  const ref = release.ref ?? `refs/tags/${release.tag}`;
  const commit = (await run('git', ['rev-parse', '--verify', '--end-of-options', `${ref}^{commit}`], root)).trim();
  await run('git', ['archive', '--format=tar', `--output=${archive}`, commit], root);
  await run('tar', ['-xf', archive, '-C', directory], root);
  const paths = path.join(directory, 'site/lib/paths.mjs');
  await writeFile(paths, patchBase(await readFile(paths, 'utf8')));
  await installAndBuild(directory, mainBase + version.path, release.tag);
  return path.join(directory, '_site');
}

async function buildNext(version, work) {
  await installAndBuild(root, mainBase + version.path, 'main');
  const built = path.join(work, 'next');
  await cp(output, built, { recursive: true });
  await rm(output, { recursive: true });
  return built;
}

const htmlFiles = async directory => (await readdir(directory, { recursive: true }))
  .filter(file => file.endsWith('.html')).map(file => file.split(path.sep).join('/'));

async function assemble(builds, versions, work) {
  const latest = builds.get(versions[0]);
  const shell = await readFile(path.join(latest, '404.html'), 'utf8');
  const alias = `${versions[0].version}/`;
  const reserved = ['versions', alias, ...versions.slice(1).map(version => version.path)];
  const taken = await readdir(latest);
  for (const name of reserved) {
    if (taken.includes(name.replace(/\/$/, ''))) throw Error(`The latest release already has a ${name} page`);
  }

  const pages = new Map();
  for (const version of versions) pages.set(version.path, new Set(await htmlFiles(builds.get(version))));
  const released = [...pages.get('')];
  await mkdir(path.join(latest, 'versions'));
  await writeFile(path.join(latest, 'versions/index.html'), versionsPage(shell, versions));
  pages.get('').add('versions/index.html');

  const site = path.join(work, 'site');
  for (const current of versions) {
    const directory = builds.get(current);
    for (const file of pages.get(current.path)) {
      const target = path.join(directory, file);
      const html = await readFile(target, 'utf8');
      await writeFile(target, decorate(html, { file, current, versions, pages }));
    }
  }
  // The latest first, so that the others are added inside it.
  for (const version of versions) {
    await cp(builds.get(version), path.join(site, version.path), { recursive: true });
  }
  for (const file of released.filter(file => file !== '404.html')) {
    const target = path.join(site, alias, file);
    await mkdir(path.dirname(target), { recursive: true });
    await writeFile(target, forwardingPage(file));
  }
  // The app, the README and people link to the main address of pages that are not released yet.
  const next = versions.at(-1).path;
  for (const file of pages.get(next)) {
    if (pages.get('').has(file)) continue;
    const target = path.join(site, file);
    await mkdir(path.dirname(target), { recursive: true });
    await writeFile(target, forwardingPage(file, next));
  }
  for (const file of ['selector.css', 'selector.js']) {
    await cp(path.join(root, 'site/versions', file), path.join(site, 'versions', file));
  }
  // scripts/check-site.py reads this to check each version on its own.
  await writeFile(path.join(site, 'versions/versions.json'), JSON.stringify({ alias, versions }, null, 2));
  return site;
}

async function main() {
  const started = Date.now();
  const releases = selectReleases(await readReleases(process.argv.slice(2)));
  if (!releases.length) throw Error('No published release to put at the main address.');
  const versions = layout(releases);
  console.log(`Building ${versions.map(version => version.version ?? 'next').join(', ')}`);

  await rm(output, { recursive: true, force: true });
  const work = await mkdtemp(path.join(tmpdir(), 'elevenclock-site-'));
  try {
    const builds = new Map();
    const queue = [...versions];
    let failure;
    // Separate copies and output folders, so builds can run side by side. Next is the
    // only one that uses this checkout.
    await Promise.all(Array.from({ length: PARALLEL }, async () => {
      for (let version; !failure && (version = queue.shift());) {
        const release = releases.find(release => release.version === version.version);
        const from = Date.now();
        try {
          builds.set(version, release ? await buildRelease(release, version, work) : await buildNext(version, work));
          console.log(`Built ${version.version ?? 'next'} in ${((Date.now() - from) / 1000).toFixed(1)} s`);
        } catch (error) {
          // Let the other builds finish before the folder is removed.
          failure = error;
        }
      }
    }));
    if (failure) throw failure;
    await cp(await assemble(builds, versions, work), output, { recursive: true });
  } catch (error) {
    await rm(output, { recursive: true, force: true });
    throw error;
  } finally {
    await rm(work, { recursive: true, force: true });
  }
  console.log(`Website built in _site in ${((Date.now() - started) / 1000).toFixed(1)} s`);
}

await main();
