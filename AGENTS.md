# Sleaze's Mic Processor

A native Windows app that captures a physical microphone, processes it with a chain of nine built-in effects and the VST2, VST3, and CLAP effect plugins that the user adds, and renders it to a virtual audio cable that other apps record. It replaces Equalizer APO, LightHost, SoundVolumeView, NirCmd, and microphone startup scripts. It does one thing and does it right: it is not a DAW, a general-purpose plugin host, a general audio router, or a driver project.

## Project metadata

Use this metadata wherever the app needs it.

```yaml
displayName: Sleaze's Mic Processor
name: MicProcessor
description: A native Windows microphone processing utility written in Rust.
url: https://github.com/sleaze5/mic-processor
identifier: com.github.sleaze5.micprocessor
license: MIT
copyright: Copyright (c) 2026 sleaze

author:
    displayName: sleaze
    username: sleaze5
    url: https://github.com/sleaze5

application:
    packageName: mic-processor
    executableName: mic-processor.exe
    dataDirectory: MicProcessor
```

## Technology stack

- Language: Rust, edition 2024, at the version that `rust-toolchain.toml` pins
- Workspace: one package, `mic-processor`, with a library and the binary, and the `xtask` member
- UI: GPUI `0.3`, the official crate of Zed, with no WebView, and `gpui_platform` `0.3`, which starts GPUI on Windows
- Font and icons of the UI: Geist with its license, and the icons of the project, in `assets/`
- Audio: `wasapi` `0.28` and `windows` `0.62` for WASAPI streams and Core Audio, `rtrb` for lock-free bounded queues, and `rubato` `5` for resampling
- Settings: `serde` and `serde_json`
- Build: `winresource`, which embeds the Windows version resource from `src/metadata.rs` and the icon
- Noise suppression: `nnnoiseless` `0.5`, a Rust port of RNNoise with its model, and `deep_filter` `0.5.6` from the DeepFilterNet Git repository, the Rust runtime of DeepFilterNet3 with its model, on `tract` `0.19` and `ndarray` `0.15`
- Plugins: `vst3` `0.3` for the VST3 bindings and `clap-sys` `0.6` for the CLAP bindings. VST2 has no maintained crate, so the app implements the VST 2.4 ABI itself.
- Window handle: `raw-window-handle` `0.6`, the traits through which GPUI gives the handle of its window. The tray icon uses the native APIs through `windows`.

Use this stack. Do not add a dependency when the stack can solve the problem. Justify a necessary addition in the change summary, and check its license as [CI_CD.md](./docs/CI_CD.md#dependencies) describes.

## Tasks

Run every project command through `cargo xtask <task>`. The `xtask` member defines the tasks. Do not run Clippy, rustfmt, or the tests directly.

- `check`: runs Clippy on all targets and treats every warning as an error. `check --fix` applies the Clippy fixes, then checks.
- `format`: formats the code. `format --check` fails when a file is not formatted.
- `test`: runs every test except the hardware tests. `test --hardware` also runs the ignored hardware tests, which need a microphone and VB-CABLE.
- `fix`: applies the Clippy fixes, formats, checks, and tests.

A change is done when `cargo xtask fix` passes and you read the full output. Do not add or remove tasks unless the request requires it. If it does, state the pros and cons.

## Documentation

Read every document before you make a change. Each document owns one topic and links to the others instead of repeating them.

- [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md): modules, dependency direction, errors, concurrency, persisted formats, and logging
- [docs/AUDIO.md](./docs/AUDIO.md): the signal path, real-time rules, capture modes, blocks, clock drift, latency, and the effects
- [docs/CI_CD.md](./docs/CI_CD.md): versions, workflows, releases, and dependencies
- [docs/CODE.md](./docs/CODE.md): self-documenting code, comments, naming, Rust rules, and tests
- [docs/DESIGN.md](./docs/DESIGN.md): UI principles, design standards, accessibility, and motion
- [docs/GIT.md](./docs/GIT.md): commits, branches, pull requests, issues, and merging
- [docs/PLATFORM.md](./docs/PLATFORM.md): supported platforms, user-mode limits, Windows integration, and data storage
- [docs/WRITING.md](./docs/WRITING.md): all text, capitalization, the document format, and the glossary of terms and verbs
- [ROADMAP.md](./ROADMAP.md): the plan to the alpha

The documents give rules and point to the code. The code documents its own details, as [CODE.md](./docs/CODE.md#self-documenting-code) describes.

### Following the documentation

The documents are the law when you make a change, and strong suggestions when the user discusses one.

- When you make a change, follow every rule.
- When the user brainstorms, suggests an idea, or rethinks a part of the project, treat the rules as the current decisions, not as limits. Judge the idea on its merits. You may say which rule the idea would change, but never use a rule as a reason against the idea.
- The latest instruction of the user wins over a rule after the user confirms it. If an instruction conflicts with a rule, name the rule, list the benefits and trade-offs, and ask for confirmation before you make the change.

### Changing the documentation

Treat the documents as read-only. Change them only in these cases:

- Change `README.md` or `AGENTS.md` only when the user asks for a change to that file. `README.md` presents the project to users, and `AGENTS.md` is the entry point for agents.
- Change a rule in `docs/` only after the user confirms it. When the user confirms an instruction that conflicts with a rule, update the rule in the same change, so that the documents match the code. Tell the user which rule you will update before you change it.
- An editable list in `docs/` starts with the italic line "_Editable list: …_". When your change adds, removes, or renames a part that the list names, or makes an entry wrong, update the entry without confirmation. Change only entries, never a rule, and state each changed entry in the change summary.

## Priorities

If rules conflict, the earlier item wins.

1. Audio stays correct, and the route never feeds back or switches devices silently.
2. Audio threads stay real-time safe, and the app stays low-latency and resource-efficient.
3. The app stays user-mode and self-contained.
4. The UI stays consistent, honest, and accessible.
5. Code stays in the correct module.
6. Code stays simple, readable, statically checked, and tested where a test can catch a real bug.

## Agents checklist

Before you change anything:

- [ ] You read every document in `docs/`.
- [ ] You read the code that you will change, its callers, and the closest existing pattern.
- [ ] You searched for a module, a function, or a task that already does the work.
- [ ] The request does not conflict with a rule. If it does, you asked for confirmation, as [Following the documentation](#following-the-documentation) describes.

After you change something:

- [ ] The change does only what the task asks, with no unrelated refactoring.
- [ ] The change passes the checklist of each document that applies: [Architecture](./docs/ARCHITECTURE.md#architecture-checklist), [Audio](./docs/AUDIO.md#audio-checklist), [CI/CD](./docs/CI_CD.md#cicd-checklist), [Code](./docs/CODE.md#code-checklist), [Design](./docs/DESIGN.md#design-checklist), [Git](./docs/GIT.md#git-checklist), [Platform](./docs/PLATFORM.md#platform-checklist), and [Writing](./docs/WRITING.md#writing-checklist).
- [ ] `cargo xtask fix` passed, and you read the full output. A change with a failed or skipped step is not done.
- [ ] The change summary states what the documents ask you to state, such as a new dependency, a new design pattern, or a changed entry of an editable list.
- [ ] The change summary reports what you could not verify, such as behavior on real devices. Compilation alone never proves device behavior.
