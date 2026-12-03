# CI/CD

This file gives the rules for the version, the workflows, releases, and dependencies. [PLATFORM.md](./PLATFORM.md) covers the supported platforms, and [GIT.md](./GIT.md) covers how a change reaches `main`.

## Version

- The `version` field of `Cargo.toml` is the only source of the app version. Do not write the version anywhere else.
- Write the version as `MAJOR.MINOR.PATCH`, with an optional `-PRERELEASE` suffix.

## Reproducible builds

- Commit `Cargo.lock` and `rust-toolchain.toml`, so that every build uses the same dependencies and the same Rust version.

## Workflows

GitHub Actions run the checks on Windows x64. Release builds come later.

- CI runs the same `cargo xtask` tasks as a local build.
- Define each step once, and reuse it in every workflow that needs it.

### Workflows and actions

_Editable list: keep its entries current without confirmation, as [AGENTS.md](../AGENTS.md#changing-the-documentation) describes._

- `.github/workflows/ci.yml`: runs the format check, Clippy, and the tests as parallel jobs for each push to `main` and each pull request that changes more than documents, and passes in the `CI result` job only when all three pass. Format runs on the free `ubuntu-latest` runner, and Clippy and the tests on the free `windows-latest` runner.
- `.github/workflows/xtask.yml`: a reusable workflow that runs one `cargo xtask` task on one runner. Each job of CI calls it.
- `.github/actions/setup-rust`: a composite action that every task uses. It creates a dev drive on Windows, turns off real-time scanning, installs the toolchain of `rust-toolchain.toml`, and restores the caches.
- `actions/checkout`: checks out the repository.
- `samypr100/setup-dev-drive`: puts Cargo, rustup, and the target directory on a ReFS dev drive, which builds faster on Windows.
- `mozilla-actions/sccache-action`: caches each compiled crate in the GitHub Actions cache, shared by every job and branch.
- `Swatinem/rust-cache`: keeps the Cargo registry and Git sources between runs. Only `main` saves it.

## Releases

- A release contains only the executable, `LICENSE`, and the third-party license notices.
- A release never contains a driver.

## Dependencies

- Add a dependency only when the stack in [AGENTS.md](../AGENTS.md#technology-stack) cannot solve the problem. Justify each addition in the change summary.
- Before you add a dependency, verify that its license is compatible with MIT. MIT, Apache-2.0, BSD, and Zlib are compatible. Never add GPL or AGPL code.
- Keep every third-party notice that a license requires.

## CI/CD checklist

- [ ] The version changed only in the `version` field of `Cargo.toml`.
- [ ] `Cargo.lock` and `rust-toolchain.toml` are committed.
- [ ] Each workflow step has one definition and runs the same tasks as a local build.
- [ ] A release contains only the executable, `LICENSE`, and the third-party license notices.
- [ ] Each new dependency has a justification and a license that is compatible with MIT, and its required notices are kept.
