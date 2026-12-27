// Runs a module script in a headless browser against a disposable page, for the
// website's tests. No JavaScript DOM or browser-driver dependency is needed.
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join, resolve, basename } from 'node:path';
import { pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';

function browserPath() {
  if (process.env.CLOCK_TEST_BROWSER) return process.env.CLOCK_TEST_BROWSER;
  const directories = (process.env.PATH ?? '').split(delimiter);
  const candidates = process.platform === 'win32'
    ? [join(process.env['ProgramFiles(x86)'] ?? '', 'Microsoft/Edge/Application/msedge.exe'),
       join(process.env.ProgramFiles ?? '', 'Microsoft/Edge/Application/msedge.exe'),
       join(process.env.ProgramFiles ?? '', 'Google/Chrome/Application/chrome.exe')]
    : directories.flatMap(directory => ['google-chrome', 'chromium', 'chromium-browser', 'microsoft-edge'].map(name => join(directory, name)));
  return candidates.find(candidate => existsSync(candidate));
}

// The address of a script of the site, for an import in the page.
export const siteScript = name => JSON.stringify(pathToFileURL(resolve('site/src/scripts', name)).href);

// Loads `body` and returns the page as it is when its scripts are done, or
// `undefined` after skipping the test where there is no browser.
export function runInBrowser(t, body, { hash = '', budget = 5000 } = {}) {
  const browser = browserPath();
  if (!browser) {
    assert.ok(!process.env.CI, 'Install Chromium, Chrome or Edge, or set CLOCK_TEST_BROWSER to its executable.');
    t.skip('No Chromium, Chrome or Edge found; set CLOCK_TEST_BROWSER to run this test.');
    return undefined;
  }
  const directory = mkdtempSync(join(tmpdir(), 'elevenclock-page-'));
  try {
    const fixture = join(directory, 'page.html');
    writeFileSync(fixture, `<!doctype html><html><meta charset="utf-8"><body>${body}</body></html>`);
    // Headless browsers occasionally hang on startup on shared CI runners; retry a
    // timeout once with a fresh profile. Any other failure is reported as is.
    const args = attempt => ['--headless', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
      '--allow-file-access-from-files', `--user-data-dir=${join(directory, `profile${attempt}`)}`,
      '--dump-dom', `--virtual-time-budget=${budget}`, pathToFileURL(fixture).href + hash];
    let run;
    for (let attempt = 0; attempt < 2; attempt++) {
      run = spawnSync(browser, args(attempt), { encoding: 'utf8', timeout: 30_000, maxBuffer: 4 * 1024 * 1024, windowsHide: true });
      if (run.error?.code !== 'ETIMEDOUT') break;
    }
    assert.ifError(run.error);
    assert.equal(run.status, 0, run.stderr);
    return run.stdout;
  } finally {
    // Verify the exact disposable directory before recursive cleanup on Windows.
    assert.equal(dirname(resolve(directory)), resolve(tmpdir()));
    assert.ok(basename(directory).startsWith('elevenclock-page-'));
    rmSync(directory, { recursive: true, force: true, maxRetries: 20, retryDelay: 50 });
  }
}
