# Rust dependency policy

For developers adding or updating a dependency.

## Adding or updating

1. Explain the product need, maintenance, feature selection and license impact. Keep the
   apps free of external command parsers, async runtimes and web UI runtimes.
2. Update in a dedicated pull request against the default branch, and commit `Cargo.lock`;
   all checks and builds use `--locked`. Transitive updates need the same checks.
3. Run the Linux and Windows jobs and the advisory and license checks. Regenerate the
   license inventory on demand:

   ```sh
   cargo metadata --locked --format-version 1 > dependency-metadata.json
   python3 scripts/rust-license-check.py dependency-metadata.json
   python3 scripts/test-rust-license-check.py
   ```

4. Review the inventory. Release packaging must keep the applicable notices and satisfy the
   selected terms; SPDX metadata is no substitute for shipping attribution.
5. Do not raise the declared `rust-version` merely to absorb an update; record the reason if
   it changes.
6. A new system DLL needs a place in the release allowlist in `scripts/rust-release.py`.

`windows-bindgen`, `windows-core` and `windows-numerics` come from windows-rs and must stay
compatible, so Renovate updates them as one group. Their version numbers can differ: take
the pairing from the `windows-bindgen` readme. A bump regenerates the bindings
(`cargo run -p clock-bindgen --locked`) in the same pull request.

Dependabot also follows the default branch for GitHub Actions (daily) and Cargo (weekly).

## Licenses

The project is Apache 2.0 ([licensing](licensing.md)). CI fails on terms outside the
reviewed set and on missing LICENSE, COPYING or NOTICE text.

- Releases ship no dependency source, because every allowed license is permissive; where
  LGPL is an alternative, MIT is selected. **Do not add a dependency whose license requires
  source distribution** (MPL-2.0, or (L)GPL without a permissive alternative) without
  revisiting this decision.
- Where a reviewed OR expression also offers LGPL, BSD-2-Clause or the LLVM exception, this
  project selects MIT. That approves none of those on their own, nor any other expression
  containing MIT: each accepted expression is listed in the checker.
- Original notices that a crate does not publish are retained in the
  [supplemental notice manifest](dependency-notices/README.md). These are not exemptions.

## Advisories

CI's cargo-audit denies warnings, and unavailable advisory data is a failure. No finding is
silently suppressed. **There are no exceptions.** One needs a reviewed, dated rationale in
the `[advisories] ignore` list of a `.cargo/audit.toml` at the repository root, a row here
(advisory, crate, date and rationale) and a remediation issue.

## Notes on particular dependencies

- `clock-core` stays free of persistence dependencies.
- Criterion adds `alloca`, which needs the MSVC toolchain for the Windows target, so that
  target's full Clippy runs on the Windows runner.
- On Unix development hosts `clock-windows` uses `libc` for no-follow report opens in
  portable tests. It adds nothing to shipped binaries.
- The launcher forbids network DLLs.
- Blurt and SlickClock share a workspace `windows-sys` version and select the Win32
  features they use in their own manifests. Their `embed-manifest` build dependency
  supports native MSVC and GNU cross-builds. The clock uses generated Win32 bindings.
- Blurt uses the same `time` calendar as the clock for ISO weeks and Gregorian dates.
  This keeps the standalone command bar independent of the clock crates.

## Optional features

A heavyweight or network-dependent capability needs an explicit design decision before
implementation. It covers:

- product need, and dependency size, maintenance and license impact;
- data collected and sent: destination, consent, retention and redaction in diagnostics;
- ownership of background work, cancellation, timeouts, failure recovery and shutdown;
- how disabling it removes its work and resources, and how it behaves offline.

The default app stays usable offline, without network access or mandatory accounts, unless
a reviewed product-policy change says otherwise. An optional feature must not silently add
startup traffic or background polling.
