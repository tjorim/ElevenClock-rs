#!/usr/bin/env python3
"""Print one version's section of CHANGELOG.md as GitHub release notes.

The page is the only source. Its relative links and images are made absolute, to the
files of the release's tag. Fails when the version has no section, or an empty one.
"""
from pathlib import Path
from urllib.parse import urlsplit
import argparse
import posixpath
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
SOURCE = "CHANGELOG.md"
LINK = re.compile(r"(!?)(\[[^\]]*\])\(([^)\s]+)\)")


def subsection(text, level, title):
    parts = re.split(rf"^{level} (.+?)[ \t]*$", text, flags=re.MULTILINE)
    found = [body for heading, body in zip(parts[1::2], parts[2::2]) if heading == title]
    if len(found) != 1:
        raise ValueError(f"{SOURCE} needs exactly one '{level} {title}' section, found {len(found)}")
    return found[0].strip()


def section(text, version):
    """Only clock entries belong in the ElevenClock-rs update feed."""
    clock = subsection(text, "##", "ElevenClock-rs")
    body = subsection(clock, "###", f"Version {version}")
    if not re.search(r"^(?!#|\s*$)", body, flags=re.MULTILINE):
        raise ValueError(f"the '### Version {version}' section of {SOURCE} is empty")
    # Keep the original heading depth in GitHub releases.
    return re.sub(r"^#### ", "### ", body, flags=re.MULTILINE)


def absolute(body, repository, tag, root=ROOT):
    """Relative links work on the website, not in a release."""
    def replace(match):
        image, label, target = match.groups()
        parts = urlsplit(target)
        if parts.scheme or parts.netloc:
            return match.group(0)
        path = posixpath.normpath(posixpath.join(posixpath.dirname(SOURCE), parts.path)) if parts.path else SOURCE
        if path.startswith("../") or not (root / path).is_file():
            raise ValueError(f"{SOURCE} links to {target}, which does not exist")
        host = "https://raw.githubusercontent.com" if image else "https://github.com"
        url = f"{host}/{repository}/{tag}/{path}" if image else f"{host}/{repository}/blob/{tag}/{path}"
        return f"{image}{label}({url}{'#' + parts.fragment if parts.fragment else ''})"
    return LINK.sub(replace, body)


def unwrap(body):
    """GitHub shows a line break inside a paragraph of a release, the website does not."""
    lines, fenced = [], False
    for line in body.split("\n"):
        fence = line.lstrip().startswith("```")
        starts = fence or not line.strip() or re.match(r"\s*([-*+] |\d+\. |[#>|])", line)
        if fenced or starts or not lines or not lines[-1].strip() or re.match(r"#|\s*```", lines[-1]):
            lines.append(line)
        else:
            lines[-1] += " " + line.strip()
        fenced ^= fence
    return "\n".join(lines)


def notes(version, repository, root=ROOT):
    text = (root / SOURCE).read_text(encoding="utf-8")
    return unwrap(absolute(section(text, version), repository, f"v{version}", root)) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", help="for example 0.6.0")
    parser.add_argument("--repository", default="tjorim/ElevenClock-rs")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    try:
        sys.stdout.write(notes(args.version, args.repository))
    except (OSError, ValueError) as error:
        sys.exit(f"release-notes: {error}")


if __name__ == "__main__":
    main()
