<!-- AGENTS: DO NOT TOUCH -->

<div align="center">

<img src="assets/icon.png" alt="Sleaze's Mic Processor icon" width="96" height="96">

# Sleaze's Mic Processor

A native Windows app that processes your microphone with a chain of studio effects and sends it to a virtual microphone that every app can record.

[![Latest release](https://img.shields.io/github/v/release/sleaze5/mic-processor?include_prereleases&label=release)](https://github.com/sleaze5/mic-processor/releases) [![CI](https://img.shields.io/github/actions/workflow/status/sleaze5/mic-processor/ci.yml?branch=main&label=CI)](https://github.com/sleaze5/mic-processor/actions/workflows/ci.yml) [![License](https://img.shields.io/github/license/sleaze5/mic-processor)](LICENSE)

[![Download for Windows x64](https://img.shields.io/badge/Windows-x64-0969da?style=for-the-badge&labelColor=24292f&logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTAgMGgxMS40djExLjRIMHpNMTIuNiAwSDI0djExLjRIMTIuNnpNMCAxMi42aDExLjRWMjRIMHpNMTIuNiAxMi42SDI0VjI0SDEyLjZ6Ii8%2BPC9zdmc%2B)](https://github.com/sleaze5/mic-processor/releases/latest)

[All releases](https://github.com/sleaze5/mic-processor/releases) | [Getting started](#getting-started) | [Effects](#effects) | [Building from source](#building-from-source)

</div>

Sleaze's Mic Processor replaces Equalizer APO, LightHost, SoundVolumeView, NirCmd, and microphone startup scripts with one app. It runs in user mode, so it needs no driver and no administrator rights.

## Features

- **Route:** Captures your microphone, runs it through the effect chain, and renders it to a cable such as [VB-CABLE](https://vb-audio.com/Cable/).
    - Corrects the clock drift between the two devices.
    - Opens the input device in Shared Raw, Shared, or Exclusive mode.
- **Effect chain:** Nine built-in effects with presets, grouped by purpose, and your own VST2, VST3, and CLAP effect plugins with their editors. Drag to reorder them, and bypass one effect or the whole chain.
- **Profiles:** Save sets of sound settings and switch between them. Export them as JSON and import them on another computer.
- **Signal view:** See the waveform, spectrum, spectrogram, peak, and loudness of the input and the processed output.
- **Monitoring:** Listen to the processed signal on headphones with its own volume.
- **Mute:** Mute from any app, also in a game, with a shortcut. An overlay and the tray icon show the state.
- **Windows integration:** Set the virtual microphone as the default microphone, freeze device volumes, start with Windows, and run from the tray.
- **Native and private:** Built in Rust with [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), with no web view and no telemetry.

## Effects

The categories group the effects in the Add effect menu. The chain runs the effects in any order that you set.

| Category | Effect | What it does |
| --- | --- | --- |
| Gain | **Preamp** | Changes the level, inverts the polarity, and removes DC offset. |
| Tone | **Parametric EQ** | Raises or lowers frequency ranges with up to 16 bands: peaking, shelf, high pass, low pass, notch, and band-pass. |
| Dynamics | **Leveler** | Moves the loudness slowly toward a target in LUFS, except during pauses. |
| Dynamics | **Compressor** | Lowers the level above a threshold by a ratio, with automatic release and makeup gain. |
| Dynamics | **True Peak Limiter** | Keeps true peaks below a ceiling in dBTP, with 8x oversampled peak detection and lookahead. |
| Noise reduction | **Noise Gate / Expander** | Lowers the sound below a threshold, by a fixed range or by a ratio. |
| Noise reduction | **RNNoise Suppression** | Removes noise with the RNNoise neural network, and can keep only the voice. |
| Noise reduction | **DeepFilterNet Suppression** | Removes noise with the DeepFilterNet3 neural network, with SNR thresholds and a post-filter. |
| Sibilance and plosives | **De-esser** | Lowers sibilance above a frequency, in that band or in the whole signal. |

## Getting started

1. Install a cable, such as [VB-CABLE](https://vb-audio.com/Cable/). The app does not include one.
2. Download `mic-processor-<version>-amd64.exe` from the [latest release](https://github.com/sleaze5/mic-processor/releases/latest) and run it. It needs no installer.
3. Select your microphone as the input device, and CABLE Input as the output device.
4. In Discord, OBS, or any other app, select CABLE Output as the microphone. Or select **Set as default microphone** in the app.

Requires Windows 10 or Windows 11, x64. The app saves its settings, profiles, and log in `%LOCALAPPDATA%\MicProcessor\`.

## Building from source

Requirements:

- [Rust](https://rustup.rs). The repository pins the toolchain in `rust-toolchain.toml`, and rustup installs it on the first build.
- [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the **Desktop development with C++** workload.

Build and run the app:

```sh
git clone https://github.com/sleaze5/mic-processor.git
cd mic-processor
cargo run --release
```

`cargo build --release` writes the executable to `target/release/mic-processor.exe`.

## License

Sleaze's Mic Processor is released under the [MIT License](LICENSE).

Copyright (c) 2026 sleaze

The app includes third-party works that keep their own licenses. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), and `THIRD_PARTY_LICENSES.txt` in each release.

VB-CABLE is third-party donationware by VB-Audio Software. This project is not affiliated with VB-Audio Software.
