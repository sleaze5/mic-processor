# Roadmap

This file lists the work from the current skeleton to an alpha that replaces Equalizer APO, LightHost, SoundVolumeView, NirCmd, and the microphone startup scripts in daily use. [AGENTS.md](./AGENTS.md) gives the rules, and [docs/AUDIO.md](./docs/AUDIO.md) gives the audio requirements that each step must meet.

A checked item builds, and its tests pass. An item that needs real devices is checked only after a check on real devices, and says so. Items under "After the alpha" are not needed for daily use.

## 1. Foundation

- [x] Cargo package with a library and the binary, the `xtask` member, a pinned toolchain, rustfmt, and strict Clippy lints
- [x] Governance documents: `AGENTS.md` and `docs/`, with the glossary in `docs/WRITING.md`
- [x] Project metadata in `src/metadata.rs`, and the Windows version resource from `build.rs`
- [x] Settings: versioned JSON in `%LOCALAPPDATA%\MicProcessor\`, a default for each invalid field, a backup of unreadable files, and atomic writes
- [x] Endpoint listing with names, interface names, IDs, sample rates, and channel counts
- [x] VB-Audio cable detection by interface name, so that renamed endpoints still pair
- [x] Route selection: saved endpoints are never replaced, the first launch uses the default microphone and the first VB-Audio cable, and capturing the virtual microphone of the cable is rejected
- [x] Engine core: decoding of 16-bit, 24-bit, 32-bit, and float formats, the channel mix, resampling to 48 kHz, blocks, the queue, drift correction, and mono to every output channel
- [x] Simulation tests of the engine core: clock drift of 1000 ppm, every block size, 44.1 kHz input and output, the channel mix, and scheduling jitter
- [x] WASAPI streams on their own threads with the Pro Audio MMCSS task, event-driven, in Shared, Shared Raw with a visible fallback, and Exclusive mode
- [x] A basic GPUI window: the route, the formats, the status, real peak meters of the signal taps, the queue latency, the underrun and overrun counts, and the input device list

## 2. Route on real devices

- [ ] Pass the hardware test, `cargo xtask test --hardware`: the microphone reaches CABLE Output only while the route runs. Close LightHost first, because it also plays into CABLE Input. Speak during the test, because the Sound Blaster G3 sends exact zeros while the room is quiet.
- [x] Open the Sound Blaster G3 microphone and CABLE Input on real devices: both at 48 kHz, 2 channels, float. Shared Raw fell back to Shared, the queue held 20 ms to 40 ms, and no underrun or failure happened in runs of about 10 seconds.
- [ ] Decide how to skip Equalizer APO on the Sound Blaster G3. Its driver does not support raw processing, so Shared mode applies the APO. Remove Equalizer APO from the device, or turn on "Allow applications to take exclusive control of this device" and use Exclusive mode.
- [ ] Check the route with Windows Sound settings, Discord, OBS, a browser, and two apps that record CABLE Output at the same time
- [ ] Check Shared Raw on a device that supports raw processing, and the fallback on one that does not
- [ ] Check Exclusive mode, the error when another app holds the device, and the error when Windows does not allow exclusive mode
- [ ] Check input devices at 44.1 kHz and 96 kHz, and a cable at 44.1 kHz
- [ ] Measure the latency from the microphone to CABLE Output with a loopback measurement, and record each part: block, queue, resamplers, device buffers
- [ ] Tune the queue target with the measurement. The current target of block, half of each device period, and 2 ms is from the simulation only. Real devices held 20 ms to 40 ms in the queue, more than the simulation.

## 3. Reliability

- [x] React to device notifications: list the endpoints again when a device arrives, leaves, changes its state, or becomes a default
- [ ] Restart the route when the saved device reconnects. Never move the route to another device. Built: check it by unplugging and replugging the microphone.
- [ ] Stop and show the route when a stream is invalidated, and restart it after sleep and resume. Built for invalidation: check it on real devices, and add sleep and resume.
- [ ] Restart the route when a device changes its format, which Windows reports as a property change
- [x] Catch a panic on an audio thread, silence the route, and show the failure instead of a crash
- [ ] Log to files in the data directory, with rotation and no sensitive data
- [ ] Run the route for 8 hours with drift, and check that the queue latency stays bounded and no underrun happens
- [ ] Measure CPU and memory use while the route runs, with the window open and hidden

## 4. Effect chain

- [x] Add the `dsp` module with the common effect interface: prepare, process, reset, and latency. Each effect brings its own parameters.
- [x] Run the chain on the capture thread, on each block
- [x] Change the chain without allocation on the audio thread: prepare effects on the UI thread, send them through a bounded queue, and return removed effects for release off the audio thread
- [x] Add, remove, reorder, and bypass effects live: bypass crossfades over 10 ms, and a change of the effects fades out and back in over 5 ms each way
- [x] Turn processing off with a crossfade, while capture, mixing, resampling, and output continue
- [x] Report the latency of the chain, and delay the bypass paths by it, so that bypass never changes the timing
- [x] Simulation tests of the chain with test effects: order, bypass timing, click-free switches, processing off, and release of removed effects off the audio thread

The effects need this groundwork first. Each item is one commit.

- [x] Parameters that every effect shares: range, unit, linear or logarithmic scale, default, validation, text, and atomic values that the audio thread reads
- [x] Smoothing of parameter changes, and effect meters: input peak, output peak, gain reduction, and voice probability
- [x] Replace a running effect, because a lookahead change also changes the latency
- [x] Save the effects, their order, parameters, and bypass states in a versioned profile file
- [x] Rebuild the chain from the profile after each restart of the route
- [x] Effect cards: expand, bypass, Move up, Move down, Remove, and the Add effect menu
- [x] Parameter controls: a slider, a typed value, Reset, choices, and switches, with meters in the card

## 5. Effects

The order goes from the easiest effect to the hardest. The preamp proves the groundwork. The compressor and the gate share one detector. The limiter needs the true peak detector, RNNoise needs the frame adapter, and the Parametric EQ needs its own editor.

Each effect gets measurement tests with independent expected values. The controls follow ReaPlugs, such as ReaEQ, ReaComp, and ReaGate, in the UI of this app. Each effect exposes every direct control that microphone processing needs. No effect has a sidechain input or MIDI. The detectors of the compressor and the gate can filter their own input.

1. Preamp
2. Compressor
3. Noise Gate / Expander
4. True Peak Limiter
5. RNNoise Suppression
6. Parametric EQ

- [x] Preamp: gain in dB from a slider or a typed value, smoothing, reset to 0 dB, and polarity inversion
- [x] Compressor: threshold, ratio, knee, attack, release, automatic release, lookahead, peak detection or RMS detection with an RMS window in ms, a high pass and a low pass for the detector, makeup gain, automatic makeup gain, dry and wet levels, and gain reduction. It has no output limit, because the chain keeps its headroom until the limiter.
- [x] Noise gate and downward expander: gate or expander mode, threshold, hysteresis, ratio for the expander, range, attack, hold, release, lookahead, peak detection or RMS detection with an RMS window in ms, a high pass and a low pass for the detector, dry and wet levels, and gain reduction
- [x] True Peak Limiter: port `../true-peak-limiter`: lookahead, release, input gain, ceiling in dBTP, gain reduction, and reported latency
- [x] True Peak Limiter: replace its detection of 16x with 48 taps per phase by 8x with 24 taps per phase, a quarter of the work, and skip it while no peak can reach the ceiling
- [x] True Peak Limiter: verify the ceiling with an independent true peak meter of 32 points and 256 taps. The tolerance is 0.02 dB.
- [x] RNNoise: `nnnoiseless` under BSD-3-Clause, with a warm-up of its thread tables before the stream starts. Adapt its 480-sample frames to every block size, and scale the samples to the 16-bit range that the model expects
- [x] RNNoise: expose every control: the voice activity threshold, the grace period after voice ends, the retroactive grace period with its added latency, the maximum attenuation, the dry and wet mix with aligned latency, and the voice activity indicator
- [x] Add the license notices of the RNNoise model and code
- [x] Parametric EQ: bands that the user adds and removes, each with a switch, a filter type, a frequency with its note name, a gain, and a bandwidth in Q or octaves. A global output gain follows the bands. Reset restores the default bands.
- [x] Parametric EQ: peaking, low shelf, high shelf, high pass, low pass, notch, and band-pass filters from the Audio EQ Cookbook, with slopes of 12, 24, 36, or 48 dB per octave for high pass and low pass, and frequencies below Nyquist
- [x] Parametric EQ: Q and octave bandwidth that convert without a change of the response, with a test that compares both
- [x] Parametric EQ editor like ReaEQ: a logarithmic response graph with a grid and numbered band nodes that the user drags, and a control for each value of the selected band

## 6. Interface

- [x] Decide how to build the controls: they are building blocks in `src/ui/controls.rs`, on official GPUI `0.2.2`, without `gpui-component`
- [x] Draw the title bar in GPUI, with the window controls of Windows 11, snap layouts, and resize edges
- [x] Keyboard access for the select, slider, and switch, with visible focus
- [x] Write the design system in `docs/DESIGN.md` and the theme module: colors, type, spacing, and states
- [x] Device controls: input device, capture mode with its active mode, output device, default microphone of Windows, and block size with its duration
- [x] Selection of any output device, with a feedback warning for an output that is no VB-Audio cable. The app detects the virtual microphone of a VB-Audio cable on its own.
- [x] Channel mix controls, as the first stage of the chain: Equal, each channel alone, and Custom with a weight slider per channel and the effective percentages, applied live with a 20 ms ramp
- [x] Signal dock: the formats before and after the mono mix, the total latency with its parts in a tooltip, and dropouts when they happen
- [x] Live waveforms of the mixed input and the processed output: about 30 updates per second, minimum and maximum per 10 ms, on a decibel scale
- [x] Peak, held peak, and RMS meters on a decibel scale with clip lights, in the signal dock at the bottom of the window
- [ ] Compact diagnostics: processing load. The active capture mode, engine status, effect latency, block duration, and underrun and overrun counts show already.

## 7. Profiles

The groundwork in section 4 saves one profile. This section adds more of them.

- [ ] Move the channel mix from the settings to the profiles, with a settings migration
- [ ] Create, save, duplicate, rename, delete, and switch profiles
- [ ] Save the EQ bandwidth units
- [ ] Handle a channel mix for another channel count, and unsaved edits before a switch
- [ ] Switch profiles without a restart of the route

## 8. Monitoring

- [x] A second output with its own queue and drift correction, off by default. Built and tested in the simulation: check it on real devices.
- [x] The default playback device of Windows, unless it is the output device, and a monitor device override
- [ ] Monitoring volume that never changes the primary output
- [ ] A disconnected monitor device stops only monitoring. Built: check it on real devices.

## 9. Windows integration

- [ ] First launch setup: configure a detected VB-CABLE, or show the VB-CABLE steps with a link to `https://vb-audio.com/Cable/`, or select another device. Open it again from settings.
- [ ] Set as default microphone through an isolated `IPolicyConfig` module for the console, multimedia, and communications roles. Read the defaults again, show partial failure, and offer Windows Sound settings. Built: check it after you make another microphone the default.
- [ ] Verify `IPolicyConfig` on Windows 10 and Windows 11
- [ ] Optional default microphone assignment at startup, after the route runs, without repeats after a manual change
- [ ] Optional restore of the previous default microphone on exit, only for roles that still point to the virtual microphone
- [ ] Endpoint volume and mute of the input device and the virtual microphone, apart from preamp and monitoring gain
- [ ] Keep recording volume at 100%, through volume change notifications, without loops, and with respect for mute
- [x] Tray icon: a click opens the window. The menu has Open window and Exit.
- [ ] Tray menu: processing, monitoring, a Profiles submenu, and Start with Windows
- [x] Close to tray, while the route runs
- [ ] Start with Windows through the per-user Run value, and start minimized
- [x] Single instance: a second start opens the window of the first
- [ ] Clean shutdown

## 10. Alpha release

- [ ] GitHub Actions on Windows x64: format check, Clippy, and tests
- [ ] Release build of `mic-processor.exe` with `LICENSE` and the third-party license notices
- [ ] Version `0.1.0-alpha.1` in `Cargo.toml`
- [ ] Daily use for one week without Equalizer APO, LightHost, SoundVolumeView, NirCmd, or the startup scripts

## After the alpha

- [ ] Low-latency shared mode through `IAudioClient3`, measured against the default period
- [ ] Raw rendering into the cable, where the cable supports it
- [ ] Signed releases and update notices

## Open decisions

- The control library for the UI, as section 6 describes.
- Release builds keep the default panic unwinding, so that a panic on an audio thread can silence the route and show an error. `panic = "abort"` would end the app instead.
