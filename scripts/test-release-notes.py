#!/usr/bin/env python3
"""Portable tests for the release notes made from CHANGELOG.md."""
from pathlib import Path
import importlib.util
import re
import unittest

spec = importlib.util.spec_from_file_location("notes", Path(__file__).with_name("release-notes.py"))
notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notes)

PAGE = """# Changelog

## ElevenClock-rs

### Version 1.1.0

#### Part

New.

### Version 1.0.0

Old.

### Version 0.9.0

#### Only a heading
"""


class ReleaseNotes(unittest.TestCase):
    def test_takes_one_version_and_no_other(self):
        self.assertEqual(notes.section(PAGE, "1.1.0"), "### Part\n\nNew.")
        self.assertEqual(notes.section(PAGE, "1.0.0"), "Old.")

    def test_a_missing_doubled_or_empty_section_fails(self):
        for text, version in ((PAGE, "1.1"), (PAGE, "1.1.1"), (PAGE, "1x1.0"), (PAGE, "0.9.0"), (PAGE + PAGE, "1.0.0")):
            with self.subTest(version=version), self.assertRaises(ValueError):
                notes.section(text, version)

    def test_same_version_in_another_app_is_excluded(self):
        other = "## SlickClock\n\n### Version 1.0.0\n\nBar only.\n"
        self.assertEqual(notes.section(PAGE.replace("## ElevenClock-rs", other + "## ElevenClock-rs"), "1.0.0"), "Old.")
        self.assertEqual(notes.section(PAGE + other, "1.0.0"), "Old.")
        with self.assertRaises(ValueError):
            notes.section("## ElevenClock-rs\n\n" + other, "1.0.0")

    def test_relative_links_point_at_the_tag(self):
        def make(text):
            return notes.absolute(text, "o/r", "v1.0.0")
        self.assertEqual(make("[a](docs/contributing.md#x)"), "[a](https://github.com/o/r/blob/v1.0.0/docs/contributing.md#x)")
        self.assertEqual(make("[a](README.md)"), "[a](https://github.com/o/r/blob/v1.0.0/README.md)")
        self.assertEqual(make("[a](#x)"), "[a](https://github.com/o/r/blob/v1.0.0/CHANGELOG.md#x)")
        image = "docs/design/images/calendar/dark.png"
        self.assertEqual(make(f"![a]({image})"), f"![a](https://raw.githubusercontent.com/o/r/v1.0.0/{image})")
        self.assertEqual(make("[a](https://example.com/b)"), "[a](https://example.com/b)")
        for bad in ("[a](missing.md)", "[a](../../outside.md)"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                make(bad)

    def test_wrapped_lines_are_joined_and_blocks_stay(self):
        self.assertEqual(
            notes.unwrap("### A\nOne\ntwo.\n\n- b\n  c\n- d\n\n```\nx\ny\n```\nAfter\nit"),
            "### A\nOne two.\n\n- b c\n- d\n\n```\nx\ny\n```\nAfter it",
        )

    def test_every_clock_version_on_the_page_can_be_released(self):
        text = (notes.ROOT / notes.SOURCE).read_text(encoding="utf-8")
        clock = notes.subsection(text, "##", "ElevenClock-rs")
        versions = re.findall(r"^### (.+)$", clock, flags=re.MULTILINE)
        self.assertTrue(versions)
        for title in versions:
            self.assertRegex(title, r"^Version \d+\.\d+\.\d+$")
            self.assertNotRegex(notes.notes(title.removeprefix("Version "), "o/r"), r"\]\((?!https://)")

    def test_the_workspace_version_has_an_entry(self):
        cargo = (notes.ROOT / "Cargo.toml").read_text(encoding="utf-8")
        version = re.search(r'^version = "(\d+\.\d+\.\d+)"', cargo, flags=re.MULTILINE).group(1)
        # The page starts at 0.6.0.
        if tuple(map(int, version.split("."))) >= (0, 6, 0):
            notes.notes(version, "o/r")


if __name__ == "__main__":
    unittest.main()
