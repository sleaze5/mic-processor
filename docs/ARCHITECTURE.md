# Architecture

This file says which module owns which code, and gives the rules for errors, concurrency, persisted formats, and logging. [AUDIO.md](./AUDIO.md) gives the real-time and DSP rules, [CODE.md](./CODE.md) says how to write the code, [PLATFORM.md](./PLATFORM.md) covers Windows integration and data storage, and [DESIGN.md](./DESIGN.md) covers the UI.

The library owns the audio, the endpoints, and the settings. The binary is a presentation layer: it shows the state of the library and passes the actions of the user to it.

## Modules

_Editable list: keep its entries current without confirmation, as [AGENTS.md](../AGENTS.md#changing-the-documentation) describes._

- `src/lib.rs`: the library. It never imports GPUI.
    - `endpoints`: Core Audio endpoints: listing with the adapter of each endpoint and its hardware IDs, VB-CABLE by the hardware IDs of its driver, route selection, monitor selection, endpoint notifications with format changes, and the default microphone roles. `policy_config.rs` isolates the undocumented `IPolicyConfig` interface. `volume.rs` follows and changes the volume and the mute of an endpoint, restores the frozen values, and keeps an endpoint muted at zero volume, through the documented `IAudioEndpointVolume`.
    - `engine`: the real-time route: WASAPI stream threads, channel mixing with live changes, resampling, blocks, the effect chain, clock drift correction, format conversion, the monitor output, meters, waveforms, spectra, the loudness of the processed output, the processing load of the audio threads, and the processor usage of the app.
    - `settings`: persistence of the app settings.
    - `profiles`: persistence of the sound, the effects, and their parameters, with one file for each profile, and the versioned export format that imports one profile or all of them.
    - `logging`: the log files in the data directory, and the panic hook that writes to them.
    - `storage`: versioned JSON files with migrations, backups, and atomic writes, for `settings` and `profiles`.
    - `metadata`: the identity constants of the project, with its GitHub repository and the URLs built from it.
    - `updates`: the update check, which asks GitHub for the releases through WinHTTP and compares their tags with the version of the app by semantic versioning precedence.
    - `plugins`: the host of VST2, VST3, and CLAP effect plugins: loading, the custom VST 2.4 ABI in `vst2/abi.rs`, VST3 through the `vst3` bindings with the host objects in `vst3/host_objects.rs`, CLAP through the `clap-sys` bindings with the host in `clap/host.rs`, processing through the common effect interface and the queue that passes parameter changes to the audio thread in `processing.rs`, and the native editor window of a plugin in `editor_window.rs`.
    - `dsp`: the effects, their categories, parameters, and meters, and the common effect interface, in pure Rust with no Windows or GPUI imports. DeepFilterNet Suppression runs its model on a worker thread of its own.
- `src/main.rs`, `src/app/`, `src/chain_editor.rs`, `src/native_window.rs`, `src/tray.rs`, `src/shortcut_hook.rs`, `src/startup.rs`, and `src/ui/`: the binary. `src/app/` owns the lifecycle of the route and every user action: `effects.rs` the edits of the chain, `profiles.rs` the profiles, `windows_audio.rs` the volumes, mutes, and default roles of the devices in Windows, and `mod.rs` the rest. `chain_editor.rs` owns the sound of the current profile, with its loaded plugins and the removed plugins that wait until the chain releases them. `src/ui/` holds the GPUI window, its building blocks, and one file for each part of the window. `tray.rs` owns the tray icon, the muted badge of the tray icon and the taskbar button, the single instance, and the resume after sleep. `native_window.rs` owns the visibility of a native window and the placement of the tray menu and the mute overlay. `shortcut_hook.rs` owns the low-level keyboard hook of the mute shortcut, on its own thread, which passes every key on. `startup.rs` owns Start with Windows through the per-user Run value, and the start minimized to the tray.
- `assets/`: the font and the icons, which `src/ui/assets.rs` embeds in the executable, and the picture of the readme.
- `build.rs`: embeds the Windows version resource from `src/metadata.rs`, and the icon, the muted icon, and the mute badge from `resources/`.
- `tests/`: integration tests through the public interface of the library. `tests/route/` runs the route on simulated device clocks, `tests/chain.rs` runs the effect chain with test effects, and `tests/effects/` measures the built-in effects.
- `xtask/`: the task runner.

## Module rules

- Give each module one capability and a small, explicit interface, so that a new feature has an obvious home.
- Point every dependency toward the more stable module: `endpoints` ← `engine` ← `settings` ← binary. A module uses only the modules to its left. `dsp` depends on nothing in the app. `plugins` depends only on `dsp` and `metadata`, and `profiles` uses `plugins` for the format and state of a plugin.
- Never import a module that is more volatile than the module that imports it.
- Keep the library free of GPUI. The UI holds only presentation and interaction state, and reaches audio, endpoints, and settings only through the public interface of the library.
- A change to one module must not require changes to unrelated modules.
- Add a trait only when it has two implementations.

## Errors

- Give each error that the UI shows a `Display` text that is a complete sentence and tells the user what to do, as [WRITING.md](./WRITING.md#errors-and-notifications) describes.
- Keep internal causes, such as HRESULT codes and Windows error text, out of the UI text where possible. Keep them in the error value.
- A stream failure stops or silences the route and shows its status.
- Never switch the output device or the input device to another device on its own, also after a failure. A saved device that is unavailable stays selected.

## Concurrency

- Keep UI work, file I/O, device enumeration, and the creation and destruction of effects off the audio threads. A plugin loads, opens its editor, and unloads on the UI thread. [AUDIO.md](./AUDIO.md#real-time-rules) gives the rules for audio threads.
- Give each shared resource, such as a stream, a queue, or the settings file, one owner. Use the owner instead of a second lock.
- Never close, replace, or delete a resource while another thread uses it.
- Bound every wait, retry, and poll with a timeout or a maximum count. Say in a comment why a retry or delay exists.

## Persisted formats

The settings and the profiles are the persisted formats.

- Every persisted format stores a format version. The module that owns the format owns its version constant and an array of migrations. The compiler checks the length of the array against the version.
- Each effect in a profile also stores the version of its type, apart from the profile version. Each type owns its own array of migrations, and its version is one more than their count. An effect without a version has the current version of its type.
- To change a format, increase its version and add one migration for the previous version. To change the parameters of one effect type, add one migration for that type instead.
- A migration transforms the JSON object of one version into the JSON object of the next version.
- Name each key so that it says what the value is without the code, and end it with the unit where the value has one, in the symbol of the unit: `grace_period_ms`, `threshold_dbfs`, `frequency_hz`, `boost_time_s`, and `mix_percent`. Spell out the rest, as `block_size_samples` and `input_device_id` do.
- Store a switch as a boolean, a choice as the stable key of its option, such as `"low_shelf"`, and a number with the decimals that its control shows. A label of an option may change, but its key stays.
- Group repeated items in a list of objects instead of numbering their keys, as the `bands` of an EQ do.
- When the app reads a file, give a missing field its default, and move a value outside its range to the nearest valid value. Replace a field with its default when the field has the wrong type or no valid value is near. Keep the other fields.
- Write every field, also when it has its default value, so that a file always shows every option.
- If a file cannot be read, is not valid JSON, has no version, or has a newer version, move it to `<name>.bak` and start from the defaults.
- Write a file atomically: write a temporary file, flush it, and rename it over the original.

### Settings

Settings hold the app options: devices, capture mode, block size, the channel mix, the signal view, startup, monitoring, the output mute, its shortcut, and the device volumes that unmuting restores, and the frozen volume and mute in Windows of the microphone and the virtual microphone. The default microphone of Windows changes only when the user selects Set as default microphone, and the app never restores it. The channel mix belongs to the input device, so a new input device starts with an equal mix.

### Profiles

The app saves every change of the sound to the current profile. A profile holds sound settings only: effect order, parameters, bypass states, and EQ bandwidth display units. A device, the channel mix, or another app option never goes into a profile. A profile file holds `version` and `effects_chain`, in that order. Each built-in effect holds its `kind`, `version`, `is_bypassed`, and `parameters`, in that order, and an EQ also holds its used `bands` in their order. A plugin holds `kind` with the value `plugin`, `version`, `is_bypassed`, the full `path` to its file as the user selected it, and its `state`, in that order. The extension of the path gives the format: `.dll` for VST2, `.vst3` for VST3, and `.clap` for CLAP. The state of a VST2 plugin holds its `chunk`, or its `program_index` and `parameter_values`, the state of a VST3 plugin holds its `processor` and `controller` states, and the state of a CLAP plugin holds its `data`. Binary data is base64. A plugin whose file is missing or does not load keeps its entry unchanged. A profile with an effect of a newer version counts as newer. Import and Paste effects accept comments and trailing commas in the JSON.

## Logging

The `logging` module writes `app.log` in the data directory. A file that would grow beyond 1 MiB becomes `app.log.1`, which replaces the previous one.

- Log only on the UI thread. Audio threads report failures through shared state, and the UI thread logs them. The panic hook is the only exception, because a panic already ends the real-time work of its thread.
- Log events, not states: a start, a stop, a failure, and the result of an action. Never log the same state again on each refresh.
- Never log a path, because paths usually contain the user name.
- Write log messages as [WRITING.md](./WRITING.md#logs) describes.

## Architecture checklist

- [ ] Each change is in the module that owns its capability, and the library imports no GPUI.
- [ ] Each dependency points toward the more stable module, and each trait has two implementations.
- [ ] Each error that the UI shows is a complete sentence that tells the user what to do.
- [ ] No failure switches the input device or the output device to another device.
- [ ] UI work, file I/O, device enumeration, and effect creation and destruction stay off the audio threads.
- [ ] Each shared resource has one owner, and every wait has a bound.
- [ ] A changed persisted format has a new version and a migration for the previous version. Each write is atomic.
