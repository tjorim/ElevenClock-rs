#!/usr/bin/env python3
"""Validate the actual prefixed static output without network dependencies.

Checks a single build (`pnpm run build`), or every version of the published site
(`scripts/build-versions.mjs`), which lists them in versions/versions.json.
"""
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urljoin, urlsplit
import json
import re
import sys

ROOT = Path(__file__).resolve().parent.parent / "_site"
BASE = "/ElevenClock-rs/"
ORIGIN = "https://tjorim.github.io"
REPOSITORY = "/tjorim/ElevenClock-rs/"
# Every address the website ever had to keep, as paths of HTML files.
ADDRESSES = ROOT.parent / "scripts" / "site-addresses.txt"
# The one link of the documentation menu that leaves the website.
DEVELOPERS = "docs/developers.md"
# The addresses of developer documentation, which the menu must not have as pages.
DEVELOPER_PAGES = re.compile(r"docs/(design|adr|decisions|developers|contributing|releasing|dependenc|licensing|"
                             r"product-name|website|code-of-conduct)")
# Every release has these; the current checkout (a single build, or Next) has more.
ALWAYS = ("index.html", "docs/index.html", "404.html")
CURRENT = ("design/index.html", "theme-editor/index.html", "docs/user-guide/index.html",
           "docs/inventory/index.html", "docs/about/index.html")
MIN_PAGES = 26


class Page(HTMLParser):
    def __init__(self, text):
        super().__init__()
        self.ids = set()
        self.urls = []
        self.meta = {}
        self.canonical = None
        self.redirect = None
        self.selector = False
        self.notice = False
        self.menu = []
        self.in_menu = False
        self.feed(text)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        classes = (attrs.get("class") or "").split()
        self.selector |= "versions" in classes
        self.notice |= "version-note" in classes
        if tag == "nav" and attrs.get("aria-label") == "Documentation":
            self.in_menu = True
        if tag == "a" and self.in_menu and attrs.get("href"):
            self.menu.append(attrs["href"])
        if "id" in attrs:
            self.ids.add(attrs["id"])
        for key in ("href", "src"):
            if attrs.get(key):
                # Links of the selector and notice lead to other versions on purpose.
                self.urls.append((attrs[key], "data-carry" in attrs))
        if tag == "link" and attrs.get("rel") == "canonical":
            self.canonical = attrs.get("href")
        if tag == "meta":
            if attrs.get("http-equiv", "").lower() == "refresh":
                self.redirect = re.split(r"url=", attrs["content"], flags=re.I)[1]
                self.urls.append((self.redirect, False))
            name = attrs.get("property") or attrs.get("name")
            if name:
                self.meta[name] = attrs.get("content", "")
            if name == "og:image":
                self.urls.append((attrs["content"], False))


    def handle_endtag(self, tag):
        if tag == "nav":
            self.in_menu = False


def check_menu(root, relative, page, pages):
    """The documentation menu of this checkout leads to pages, and once to GitHub."""
    errors, developer = [], 0
    for link in page.menu:
        target = urlsplit(link)
        if target.netloc:
            developer += 1
            if not target.path.endswith("/" + DEVELOPERS):
                errors.append(f"{relative}: the menu leaves the website: {link}")
            continue
        dest = pages.get(root / target.path[len(BASE):] / "index.html")
        inside = target.path[len(BASE):].removeprefix("next/")
        if dest is None or dest.redirect or not inside.startswith("docs/") or DEVELOPER_PAGES.match(inside):
            errors.append(f"{relative}: the menu lists something that is not a page: {link}")
    if developer != 1:
        errors.append(f"{relative}: the menu needs one link to the developer documentation, has {developer}")
    return errors


def repository_file(link, repository):
    """An error for a link to a file on main that this checkout does not have."""
    target = urlsplit(link)
    found = re.fullmatch(re.escape(REPOSITORY) + r"(?:blob|tree|edit)/main/(.+)", target.path)
    if target.netloc != "github.com" or not found or (repository / unquote(found[1])).exists():
        return None
    return f"missing file in the repository: {link}"


def check(root, addresses=None):
    """Returns the errors of the site in `root` and the number of pages checked."""
    pages = {file: Page(file.read_text(encoding="utf-8")) for file in root.rglob("*.html")}
    manifest = root / "versions" / "versions.json"
    published = json.loads(manifest.read_text(encoding="utf-8")) if manifest.is_file() else None
    alias = published["alias"] if published else None
    versions = [version["path"] for version in published["versions"]] if published else [""]
    errors = []

    def folder(path):
        """The version folder a path within the site belongs to."""
        for prefix in [*versions, *([alias] if alias else [])]:
            if prefix and path.startswith(prefix):
                return prefix
        return ""

    for version in versions:
        required = ALWAYS + (CURRENT if version in ("next/",) or not published else ())
        errors += [f"{version}{name}: missing page" for name in required if root / version / name not in pages]
        count = sum(1 for file in pages if folder(file.relative_to(root).as_posix()) == version)
        if count < MIN_PAGES:
            errors.append(f"{version or 'main address'}: only {count} pages; build the landing page and all documentation pages")

    kept = [line for line in (addresses or ADDRESSES).read_text(encoding="utf-8").splitlines()
            if line and not line.startswith("#")]
    # The main address and Next; older releases have what their tag had.
    for version in ("", "next/") if published else ("",):
        errors += [f"{version}{name}: an address of the website no longer leads anywhere"
                   for name in kept if root / version / name not in pages]

    for file, page in pages.items():
        relative = file.relative_to(root).as_posix()
        current = ORIGIN + BASE + relative.removesuffix("index.html")
        own = folder(relative)
        older = own not in ("", alias)
        indexed = not page.redirect and page.meta.get("robots") != "noindex"
        # Redirect stubs and the 404 page are not shared or indexed, so they carry no social metadata.
        if indexed:
            if page.canonical != current:
                errors.append(f"{relative}: canonical is {page.canonical}, expected {current}")
            if page.meta.get("og:url") != current:
                errors.append(f"{relative}: og:url is {page.meta.get('og:url')}, expected {current}")
            for name in ("description", "og:title", "og:description", "og:image", "theme-color"):
                if not page.meta.get(name):
                    errors.append(f"{relative}: missing <meta {name}>")
        if published and own != alias and not page.redirect:
            if not page.selector:
                errors.append(f"{relative}: missing the version selector")
            if older != page.notice:
                errors.append(f"{relative}: {'missing' if older else 'unexpected'} version notice")
        if older and (page.meta.get("robots") != "noindex" or page.canonical):
            errors.append(f"{relative}: search engines must be asked to skip this page")
        if alias and own == alias:
            expected = BASE + relative[len(alias):].removesuffix("index.html")
            if page.redirect != expected:
                errors.append(f"{relative}: must forward to {expected}")
        # This checkout: a single build, or Next. Releases link to the files of their tag.
        if not published or own == "next/":
            if page.menu:
                errors += check_menu(root, relative, page, pages)
            errors += [f"{relative}: {error}" for link, _ in page.urls
                       if (error := repository_file(link, ROOT.parent))]
        # A page that only Next has forwards there from the main address.
        to_next = bool(published) and own == "" and page.redirect == BASE + "next/" + relative.removesuffix("index.html")
        for link, leaves_version in page.urls:
            leaves_version |= to_next
            target = urlsplit(urljoin(current, link))
            if target.netloc != "tjorim.github.io" or target.scheme not in ("http", "https"):
                continue
            if not target.path.startswith(BASE):
                errors.append(f"{relative}: URL escapes repository prefix: {link}")
                continue
            path = unquote(target.path[len(BASE):])
            # A link written as a path stays in its version; a full address names the main one.
            if (published and own != alias and not leaves_version and not urlsplit(link).netloc
                    and folder(path) != own and not path.startswith("versions/")):
                errors.append(f"{relative}: link leaves its version: {link}")
            dest = root / path
            if dest.is_dir():
                dest /= "index.html"
            if not dest.is_file():
                errors.append(f"{relative}: missing target: {link}")
            elif target.fragment and dest in pages and unquote(target.fragment) not in pages[dest].ids:
                # A template link is read by the page's script, it is not an anchor.
                if not target.fragment.startswith("template="):
                    errors.append(f"{relative}: missing anchor: {link}")
    return errors, len(pages), versions


if __name__ == "__main__":
    errors, count, versions = check(Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT)
    if errors:
        sys.exit("\n".join(errors))
    checked = ", ".join(version or "the main address" for version in versions)
    print(f"Checked {count} HTML pages ({checked}): metadata, internal links, anchors, assets and redirects resolve under {BASE}")
