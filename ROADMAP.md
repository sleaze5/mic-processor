# Roadmap

This file lists the work that remains until an alpha replaces Equalizer APO, LightHost, SoundVolumeView, NirCmd, and the microphone startup scripts in daily use. [AGENTS.md](./AGENTS.md) gives the rules, and [docs/AUDIO.md](./docs/AUDIO.md) gives the audio requirements that each step must meet.

The route, the chain of nine effects with VST2, VST3, and CLAP plugins, profiles, monitoring, the signal views, the tray, logging, CI, and the release workflow are built. An item leaves this file when it is done. An item that needs real devices is done only after a check on real devices.

## 1. Checks on real devices

The simulation tests cover the engine. These checks cover what only Windows and real devices show.

- [ ] Pass the hardware test, `cargo xtask test --hardware`: the microphone reaches CABLE Output only while the route runs. Close LightHost first, because it also plays into CABLE Input. Speak during the test, because the Sound Blaster G3 sends exact zeros while the room is quiet.
- [ ] Check the route with Windows Sound settings, Discord, OBS, a browser, and two apps that record CABLE Output at the same time.
- [ ] Check Shared Raw on a device that supports raw processing, and the fallback on one that does not.
- [ ] Check Exclusive mode, the error when another app holds the device, and the error when Windows does not allow exclusive mode.
- [ ] Check input devices at 44.1 kHz and 96 kHz, and a cable at 44.1 kHz.
- [ ] Check that the route restarts when the saved device reconnects, and never moves to another device: unplug and replug the microphone.
- [ ] Check that the route stops and shows an invalidated stream, restarts after sleep and resume, and restarts after a format change in Sound settings.
- [ ] Check that a disconnected monitor device stops only monitoring, and that the monitoring volume never changes the output.
- [ ] Check Set as default microphone for the input device and the virtual microphone on Windows 10 and Windows 11, with another microphone as the default before, and that the status follows a change in Sound settings. `IPolicyConfig` is undocumented.
- [ ] Check that each volume slider follows a change in Sound settings, and that Freeze sets the volume back after a change, moves with the slider, waits while the output is muted, and causes no loop.
- [ ] Check that the tray icon and the taskbar button show the muted badge while muted, also after the window hides to the tray and opens again, and after Explorer restarts.
- [ ] Check that each mute switch follows a change in Sound settings, and that Freeze sets the mute back after a change, waits while the output is muted, and causes no loop.
- [ ] Check Mute: CABLE Output records silence, the microphone, CABLE Input, and the virtual microphone show as muted at 0 in Sound settings, the mute and the zero volume return within a second after Sound settings or another app changes a device, unmuting restores each volume, also after a restart while muted, and Muted shows in red at the bottom left of the window.
- [ ] Check the mute shortcut: it works while another app or a game has the focus and while the window is hidden, the key still reaches that app, typing never stalls, and the shortcut works again after a restart.
- [ ] Check the mute overlay: it shows centered three quarters down the screen of the app in front, blinks when the mute changes again while it shows, over a game in a window or borderless, at the scale of each monitor, passes clicks through, never takes the focus, and hides after a moment.
- [ ] Check Start with Windows: the app starts minimized to the tray after the sign-in, and the Run value follows a moved executable.
- [ ] Check VST2, VST3, and CLAP plugins: add a 64-bit VST2 `.dll`, a VST3 bundle, and a `.clap` file, process with each at every block size, open each editor and resize it, check that each editor has the right size at 150% and at a custom scale, and after a move to a monitor with another scale, type in a text field of an editor, change a value in the editor and check that the profile saves it, restart the app and check that each plugin sounds the same, remove a plugin while the route runs, and rename a plugin file to check that its entry stays with Try again.

## 2. Latency and load

- [ ] Measure the latency from the microphone to CABLE Output with a loopback measurement, and record each part: block, queue, resamplers, device buffers.
- [ ] Tune the queue target with the measurement. The current target of block, half of each device period, and 2 ms is from the simulation only. Real devices held 20 ms to 40 ms in the queue, more than the simulation.
- [ ] Run the route for 8 hours with drift, and check that the queue latency stays bounded and no underrun happens.
- [ ] Measure CPU and memory use while the route runs, with the window open and hidden.
- [ ] Decide how to skip Equalizer APO on the Sound Blaster G3. Its driver does not support raw processing, so Shared mode applies the APO. Remove Equalizer APO from the device, or turn on "Allow applications to take exclusive control of this device" and use Exclusive mode.

## 3. Windows integration

- [ ] First launch setup: configure a detected VB-CABLE, or show the VB-CABLE steps with a link to `https://vb-audio.com/Cable/`, or select another device. Open it again from settings.
- [ ] Volume and mute of the input device and the virtual microphone in the window, apart from the preamp and the monitoring volume.

## 4. Effects

Each effect gets measurement tests with independent expected values, as the effects of the chain have, and a category in the Add effect menu.

- [ ] Plosive filter, in Sibilance and plosives: lowers the low rumble of "p" and "b" bursts only while they happen, the low-frequency counterpart of the De-esser.
- [ ] Hum remover, in Noise reduction: narrow cuts at 50 Hz or 60 Hz and their first harmonics, for ground loops and USB microphones.

## 5. Alpha release

- [ ] Version `0.1.0-alpha.1` in `Cargo.toml`.
- [ ] Daily use for one week without Equalizer APO, LightHost, SoundVolumeView, NirCmd, or the startup scripts.

## After the alpha

- [ ] Dynamic EQ, in Tone: EQ bands that cut only while their range is too loud. The De-esser and the Plosive filter cover the usual cases first.
- [ ] Low-latency shared mode through `IAudioClient3`, measured against the default period.
- [ ] Raw rendering into the cable, where the cable supports it.
- [ ] Signed releases and update notices.

## Open decisions

- Release builds keep the default panic unwinding, so that a panic on an audio thread can silence the route and show an error. `panic = "abort"` would end the app instead.
