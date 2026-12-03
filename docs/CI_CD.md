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

- `.github/workflows/ci.yml`: runs `cargo xtask format --check`, `cargo xtask check`, and `cargo xtask test` on `windows-latest` for each push to `main` and each pull request.
- `actions/checkout`: checks out the repository.
- `Swatinem/rust-cache`: keeps the Cargo registry and the build between runs, because GPUI takes long to build.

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
