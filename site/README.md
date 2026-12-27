# Website development and publishing

For developers. The website at <https://tjorim.github.io/ElevenClock-rs/> is an Astro static build: the
custom landing page, with its interactive format preview, and the Markdown documentation
for users and administrators rendered in the same shell (header, footer and documentation
navigation). Developer documentation is read on GitHub. It needs no server runtime and loads no remote fonts, analytics or
framework on the client. Each release has its own [version of the site](#versions).

## Local development

From the repository root, use Node **26.15.1** (`nvm use`) and pnpm **12.30.1**. Astro and
the Markdown processor are pinned in `package.json`; commit changes to
`pnpm-lock.yaml` together with dependency changes. CI installs the pinned pnpm
version before running `pnpm install --frozen-lockfile`.

```sh
npm install --global pnpm@12.30.1
pnpm install --frozen-lockfile
pnpm run dev
```

Open <http://127.0.0.1:4321/ElevenClock-rs/>. Markdown, layout and CSS edits refresh
in development. After adding assets, restart the command so they are copied again.
To inspect exactly what will be published:

```sh
pnpm test
pnpm run build
pnpm run check:site
pnpm run preview
```

Preview serves the same URL and repository prefix. `pnpm test` runs the routing,
link-rewriting, template and theme tests, including headless browser checks of initial
template hashes, hash navigation and draft confirmation, of the theme editor's files and
download, of the calendar preview, the tabs and the forwarding of template links, and of the
version menu. Install Chromium, Chrome
or Edge first. The tests detect Edge/Chrome on Windows or a browser on `PATH` on
Linux; `CLOCK_TEST_BROWSER` can specify its executable. It uses a disposable browser
profile and local fixture without adding a JavaScript DOM dependency.
After `pnpm run build`,
`pnpm run check:site` validates every output page: internal links, fragments, local
assets and redirect targets must resolve under `/ElevenClock-rs/`. It also checks that
every address in `scripts/site-addresses.txt` is still made, that the documentation menu
lists only pages of the website, and that links to files on `main` name files that exist.

## Versions

| Address | Shows |
| --- | --- |
| `/ElevenClock-rs/` | The latest published release |
| `/ElevenClock-rs/X.Y.Z/` | Older releases, from 0.5.0 on |
| `/ElevenClock-rs/next/` | `main`, marked as not released yet |
| `/ElevenClock-rs/versions/` | The list of versions |

The latest release also answers at its own `/X.Y.Z/` address, with a small page at each
of its routes that forwards to the main address, so such a link keeps working when that
release becomes an older one. The app's links and shared template links always use the
main address.

A page that only Next has forwards there from the main address in the same way, so links
to it work before the release.

`scripts/build-versions.mjs` builds all of it into `_site/`. It needs the release tags
in the local clone and replaces `_site/`:

```sh
git fetch --tags
pnpm install --frozen-lockfile
node scripts/build-versions.mjs --releases v0.5.0
pnpm run check:site
pnpm run preview
```

`v0.6.0=HEAD` builds a release that has no tag yet from that commit, to try the state
after it. The workflow passes `--releases-json` with the list from the GitHub API
instead; drafts, prereleases, tags other than `vX.Y.Z` and versions before 0.5.0 are
left out. The highest version number is the latest release.

- Each release is built from a temporary copy of its tag, with the `pnpm-lock.yaml`,
  pnpm version and Astro of that tag, on the current Node. Next is built from the
  current checkout, with its uncommitted changes.
- A release whose `site/lib/paths.mjs` has a fixed base (0.5.0) gets that one line
  replaced to read `SITE_BASE`. The build fails if the line is not there.
- Old tags know nothing of other versions, so the selector, the notice on older versions
  and Next, and `noindex` there are added to the built HTML, the same way for every
  version ([`site/lib/versions.mjs`](lib/versions.mjs), with `selector.css` and
  `selector.js` in `site/versions/`). Which pages each version has is known at build
  time, so the menu links to the same page where there is one, else to the home page.
  The selector goes after the header's `brand` link; the build fails on a page without it.
- Links to developer documentation and other repository files lead to the files of the
  release's tag, and from Next to `main` (the build sets `SITE_REF`). A `=<commit>` trial
  of an untagged release therefore has links that GitHub does not know yet.
- A full `https://tjorim.github.io/ElevenClock-rs/…` link in an older version or Next
  goes to that version's page. Template links, and links whose text is the address
  itself, keep the main address.
- If any version fails to build, `_site/` is removed and nothing is published.

`pnpm run build` alone builds only the current checkout, without a selector.
`check:site` handles both: with several versions it also checks that each version's
links stay inside it, that each page has the selector, and that older versions and Next
have the notice and `noindex`.

## Project structure

- `site/src/pages/index.astro`: the landing page. `home.js` runs its live clock and the
  *Try a format* box, and sends a template link on to the design page.
- `site/src/pages/design.astro`: **Design your clock**. `design.js` connects the preview
  and the tabs.
  - `editor.js` is the format editor and `share.js` the links. A link that carries more
    than the clock is added in `share.js` and `template.js`.
  - `calendar-dates.js` says which days each calendar view shows and `calendar-layout.js`
    where they are, both without a DOM. `calendar-view.js` draws them and takes the keys,
    clicks and wheel. They follow the app's
    [calendar](../crates/clock-windows/src/calendar.rs); the dates are tested against
    [shared examples](../crates/clock-core/tests/fixtures/calendar-vectors.json), which
    [a Rust test](../crates/clock-core/tests/calendar_vectors.rs) writes.
  - `theme.js`: the theme file rules, derived colors and contrast warnings, a JavaScript
    copy of the app's [`themes.rs`](../crates/clock-windows/src/calendar/themes.rs).
    `theme-editor.js` is its controls. The app and the website are tested against the same
    [examples](../crates/clock-windows/tests/fixtures/theme-vectors.json); keep them in
    step when a rule or a built-in theme changes.
- `site/src/pages/theme-editor.astro`: keeps the old address of the theme editor and
  forwards to the **Colors** tab.
- `site/src/pages/404.astro`: the not-found page GitHub Pages serves for unknown URLs.
- `site/lib/describe.mjs`: derives each documentation page's meta description from its
  first paragraph.
- `site/src/scripts/format.js`: the text of the previews. It is a small
  JavaScript copy of the format language in
  [`FORMAT.md`](../crates/clock-core/FORMAT.md); keep the tokens in sync when the
  language changes.
- `site/src/layouts/SiteLayout.astro`: shared metadata, skip link, header and footer.
- `site/src/pages/docs/[...slug].astro`: the documentation shell, sidebar, table of
  contents and the source and edit links on GitHub.
- `site/lib/nav.mjs`: the documentation menu, users first, then administrators, then one
  link to the developer documentation. `pnpm test` fails when a published page is missing
  from it or a developer page is in it.
- `site/lib/paths.mjs` and `remark-links.mjs`: which files are pages, their routes and
  Markdown URL rewriting, shared by the build and the tests.
- `site/lib/moved.mjs`: the addresses that forward elsewhere.
- `site/src/styles/global.css`: the design (the app icon's navy, ivory, orange and mint)
  for the landing page and the documentation.
- `scripts/prepare-site.mjs`: copies `assets/` and `docs/design/images/` into the
  generated `site/public/`, keeps the pre-Astro `icon.svg`, `icon.png` and
  `settings.png` URLs working and writes the forwarding pages.
- `_site/`: the generated output, ignored by Git together with `site/public/`,
  `site/.astro/` and `node_modules/`. There are no hand-maintained HTML copies of the
  Markdown.

## Markdown routes and links

The Markdown files stay where they are, so GitHub links keep working. The pages of the
website are listed in `site/lib/paths.mjs`:

| Source | Published at |
| --- | --- |
| `docs/README.md` | `docs/` |
| `docs/<name>.md`, for users and administrators | `docs/<name>/` |
| `README.md` | `docs/about/` (name, contributors, code signing and AI assistance policies) |
| `crates/clock-core/FORMAT.md` | `docs/format/` |

Every other Markdown file is developer documentation and is not published. To publish a
file, add it to `paths.mjs` and `nav.mjs`; `[...slug].astro` finds files directly in
`docs/`. A new developer page only needs a line in
[`docs/developers.md`](../docs/developers.md).

Astro's Markdown processor supplies GitHub-flavored tables, highlighted code blocks and
heading IDs. A Remark transform resolves relative links from the **source file's
directory**, maps Markdown links to published routes and keeps queries and anchors.
Images and samples under `assets/` and `docs/design/images/` are served from the same
paths within the prefix. Links to any other repository file or folder open it on
GitHub. External URLs, mail links and same-page anchors are left alone. Raw HTML in
Markdown does not pass through the transform, so keep its URLs absolute.

GitHub Pages cannot send HTTP redirects, so `scripts/prepare-site.mjs` writes a static
refresh page at every address that is not a page, listed by `site/lib/moved.mjs`. It keeps
an anchor, or follows it to the heading's new place:

- each Markdown path, for example `docs/migration.md`, leads to the published page;
- the address a developer page has or had, for example `docs/design/settings/`, leads to
  the file on GitHub;
- `docs/guide/`, which showed the README, leads to the user guide.

Older releases keep the pages of their tag.

## Repository prefix

`site/lib/paths.mjs` defines the origin, the `/ElevenClock-rs/` base and the GitHub
repository once; the layouts, landing page, Markdown transform and redirects all use
them. The versioned build sets another base with the `SITE_BASE` environment variable.
Astro prefixes its own generated assets. Do not add a second prefix by hand.

## CI and deployment

In GitHub **Settings > Pages**, choose **GitHub Actions** as the source. The Website
workflow (`.github/workflows/pages.yml`) installs the pinned toolchain, runs `pnpm install --frozen-lockfile`,
[builds every version](#versions) and checks the output. It runs:

- for pull requests and pushes to `main` that touch the site sources, Markdown, assets,
  build scripts, dependency manifests, the Node pin or the shared theme examples;
- after the release workflow (`rust-release.yml`) succeeds for a pushed tag, so that a
  new release takes over the main address. It follows that workflow because a release
  made with the workflow token starts no `release` event;
- by hand.

Only runs on `main`, other than pull requests, upload the result with
`upload-pages-artifact` and deploy it. A release published or changed by hand shows up
with the next run; start the workflow to publish it at once.

Search is deferred: about a dozen pages are reachable through the sidebar and the
per-page contents list.
