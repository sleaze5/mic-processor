# CI/CD

This file gives the rules for the version, the workflows, releases, and dependencies. [PLATFORM.md](./PLATFORM.md) covers the supported platforms, and [GIT.md](./GIT.md) covers how a change reaches `main`.

## Version

- The `version` field of `Cargo.toml` is the only source of the app version. Do not write the version anywhere else.
- Write the version as `MAJOR.MINOR.PATCH`, with an optional `-PRERELEASE` suffix.

## Reproducible builds

- Commit `Cargo.lock` and `rust-toolchain.toml`, so that every build uses the same dependencies and the same Rust version.

## Workflows

GitHub Actions run the format check and Clippy on Linux, and the tests and release builds on Windows x64. Linux minutes cost less and Linux runners build faster. Clippy checks the Windows target on Linux with the Windows SDK of `cargo-xwin`, and `cargo xtask check` does the same on any host that is not Windows. The tests run the Windows code, so they stay on Windows.

- CI runs the same `cargo xtask` tasks as a local build.
- Define each step once, and reuse it in every workflow that needs it.

### Workflows and actions

_Editable list: keep its entries current without confirmation, as [AGENTS.md](../AGENTS.md#changing-the-documentation) describes._

- `.github/workflows/ci.yml`: runs the format check, Clippy, and the tests as parallel jobs for each push to `main` and each pull request that changes more than documents, and passes in the `CI result` job only when all three pass. The format check and Clippy run on the free `ubuntu-latest` runner, and the tests on the free `windows-latest` runner. The release calls it too.
- `.github/workflows/xtask.yml`: a reusable workflow that runs one `cargo xtask` task on one runner. Each job of CI calls it.
- `.github/workflows/release.yml`: for each push to `main` that changes `Cargo.toml`, reads the version, and when its tag is free, runs CI, builds the release executable on `windows-latest`, and publishes the release. It can also run by hand from `main`.
- `.github/workflows/dependabot.yml`: turns on auto-merge with Squash and merge for each pull request of Dependabot. After each push to `main`, it updates each Dependabot branch that is behind `main` and runs CI on it.
- `.github/dependabot.yml`: opens one weekly pull request for the crates in `Cargo.lock`, one for the toolchain of `rust-toolchain.toml`, and one for the actions, with minor and patch updates only.
- `.github/actions/setup-rust`: a composite action that every task uses. It creates a dev drive on Windows, turns off real-time scanning, installs the toolchain of `rust-toolchain.toml` with the Windows target, installs `cargo-xwin` on Linux, and restores the caches.
- `actions/checkout`: checks out the repository. The release checks out without the token, so no build script can read it.
- `samypr100/setup-dev-drive`: puts Cargo, rustup, and the target directory on a ReFS dev drive, which builds faster on Windows.
- `mozilla-actions/sccache-action`: caches each compiled crate in the GitHub Actions cache, shared by every job and branch.
- `taiki-e/install-action`: installs a pinned `cargo-xwin` from its release binaries.
- `actions/cache`: keeps the Windows SDK that `cargo-xwin` downloads.
- `Swatinem/rust-cache`: keeps the Cargo registry and Git sources between runs. Only `main` saves it.

## Releases

- A release contains only the executable, `LICENSE`, and the third-party license notices.
- A release never contains a driver.
- To release, change the version in `Cargo.toml` on `main`. The release workflow publishes the release with the tag `v<version>`, and generated notes. A version with a `-PRERELEASE` suffix publishes a pre-release.
- To add notes before the generated ones, commit `.github/release-notes/v<version>.md` before the version changes.
- Never create a release tag by hand. A version that already has a tag does not release.

## Dependencies

- Add a dependency only when the stack in [AGENTS.md](../AGENTS.md#technology-stack) cannot solve the problem. Justify each addition in the change summary.
- Before you add a dependency, verify that its license is compatible with MIT. MIT, Apache-2.0, BSD, and Zlib are compatible. Never add GPL or AGPL code.
- Keep every third-party notice that a license requires.
- Dependabot takes only minor and patch updates, and each of its pull requests merges by itself once CI passes. Crates update only inside the requirements of `Cargo.toml`, so a 0.x crate never takes a breaking minor version. Change a requirement, a major version, or the `cargo-xwin` pin by hand.

## CI/CD checklist

- [ ] The version changed only in the `version` field of `Cargo.toml`.
- [ ] `Cargo.lock` and `rust-toolchain.toml` are committed.
- [ ] Each workflow step has one definition and runs the same tasks as a local build.
- [ ] A release contains only the executable, `LICENSE`, and the third-party license notices.
- [ ] Each new dependency has a justification and a license that is compatible with MIT, and its required notices are kept.
