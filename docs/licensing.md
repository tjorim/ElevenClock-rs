# Licensing and provenance

ElevenClock-rs (the Rust implementation, its tooling and the original artwork in
[`assets/`](../assets)) is licensed under the [Apache License 2.0](../LICENSE). The
original Python application and its imagery remain under GPLv3 in the upstream project.

SlickClock and Blurt adopted Apache 2.0 in the
[original SlickClock repository](https://github.com/tjorim/slickclock/pull/96). Their
[import](https://github.com/tjorim/ElevenClock-rs/pull/371) retains author attribution and
references to the original work. Blurt acknowledges its inspiration and the origins of
its compatibility information in its [README](../crates/blurt/README.md#how-this-was-made).

## Decision

On 2026-10-16 the owner stated: "We never modified or used the python code itself, we
can keep the fork in legacy gpl and change ours", and selected Apache 2.0. That
authorship statement is the basis for the license. It is not a relicensing of upstream
material, and no upstream permission is claimed.

- Root `LICENSE` is Apache 2.0; all crates inherit `license = "Apache-2.0"` from the
  workspace. Installer and ZIP copy it into `LICENSE.txt`.
- The [upstream repository](migration.md#legacy-reference) holds the GPLv3 text,
  Python sources, imagery and credits to Martí Climent and Xavier Delugo.
- Dependency licenses and original notices are unchanged and inventoried separately
  ([dependency policy](dependencies.md)).
- Apache 2.0 for this code grants no rights to the ElevenClock name; see the
  [product name](product-name.md).

## Scope confirmation (2026-10-22)

On 2026-10-22, the maintainer confirmed Apache-2.0 for all original project
material in both ElevenClock-rs and scat, including their crates and artwork,
subject to checking existing contributions and third-party exclusions. For
ElevenClock-rs this explicitly includes all original crates, tooling,
documentation, website and artwork. Existing contributions are covered only
where their rights permit; the confirmation does not establish third-party
ownership or relicense inherited material.

Dependencies, toolchain components
and their original notices retain their own licenses. The provenance review and
name/trademark limitations below remain applicable. Release packaging continues
to retain the separate dependency/toolchain notices in every package; the source is
the tagged commit on GitHub.

## Supporting review

A sampled technical review (2026-10-16) supported the authorship statement; it is not an
independent legal determination or an exhaustive audit.

- **Whole-line comparison** of the Rust sources (63 files) with the Python sources
  (15 files), whitespace-collapsed and ignoring lines under 32 characters: 7,037 Rust
  lines, 3,087 Python lines, **zero shared lines**. This cannot find translated syntax
  or adapted algorithms.
- **Targeted inspection** of structure, formatting/presets, constants and tables,
  comments and UI wording found no copied tables, paragraphs or preset lists. Shared
  items are platform identifiers (`Shell_TrayWnd`, `Shell_SecondaryTrayWnd`), strftime
  token names and short vocabulary such as Settings and Exit.

## Artwork

`assets/icon.svg` is original geometric artwork drawn directly in SVG, without tracing an
upstream image; `scripts/build-icon.cjs` renders the ICO and PNG (see
[`assets/README.md`](../assets/README.md)). It replaced an icon that was byte-identical to
the upstream one (SHA256 `ada188d1…21d08bc`).
