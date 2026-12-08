# Audio

This file gives the rules for the signal path, the audio threads, capture, blocks, clock drift, latency, and the effects. [ARCHITECTURE.md](./ARCHITECTURE.md) says which module owns the code, [PLATFORM.md](./PLATFORM.md) says which Windows APIs the app may use, and [CODE.md](./CODE.md#tests) says how to test it.

## Scope

The app processes one input device and renders it to one output device that the user selects. The chain holds the nine built-in effects and the VST2, VST3, and CLAP effect plugins that the user adds. Do not add drivers, instrument plugins, plugin scanning, other plugin formats, stereo processing, parallel graphs, multiple primary outputs, selectable internal sample rates, or audio backends other than WASAPI.

## Signal path

1. Capture the input device.
2. Mix its channels into mono with the channel mix.
3. Resample to the internal format.
4. Group the samples into blocks.
5. Run the effect chain.
6. Write the processed blocks to the queue.
7. For each output, resample with clock drift correction.
8. Convert to the format of the output device.
9. Render to the output device.

- The internal format is 48 kHz mono Float32. Never make it selectable.
- The cable controls the formats of its virtual microphone. Never claim that the virtual microphone is mono or 48 kHz.
- For VB-CABLE, render to CABLE Input. Other apps record CABLE Output.
- Never use the virtual microphone of the selected cable as the input device, because the route would capture its own output.

## Real-time rules

These rules apply to every audio thread.

- Do not allocate or free memory, take a lock, make a blocking call, do I/O, or log.
- Give every loop a fixed bound.
- Preallocate every buffer when the route is created.
- Pass audio between threads only through bounded `rtrb` queues.
- Pass meters and parameters through atomics.
- Drop an old effect instance off the audio thread.
- Use event-driven WASAPI streams, and register each audio thread with the MMCSS Pro Audio task.
- Flush subnormal numbers to zero on each audio thread, because decaying filters reach them in silence and x64 processors compute them many times slower.

## Capture modes

- Shared: the shared stream of Windows.
- Shared Raw: the default. If the input device does not support it, the app falls back to Shared and shows the fallback.
- Exclusive: the app never overrides it silently. If the input device cannot open in Exclusive, the route shows the failure.

## Blocks

- The block sizes are 64, 128, 256, 480, 512, 960, 1024, 2048, and 4096 samples. The default is 480, which is 10 ms at 48 kHz.
- Keep the block size independent of the device buffers and of the fixed sizes that an effect processes, such as the 480 samples of RNNoise.
- Never label the block size as the total latency.

## Clock drift

Two independent device clocks always drift, also at the same nominal rate.

- Each output corrects clock drift with its own adaptive resampler.
- The fill of the queue of an output drives its resampler.

## Latency

- Report latency by its parts: the block, the queue, the resampler delay, the device buffers, and the effect latency.
- Measure latency. Never promise a value.

## Effects

The built-in effects are Preamp, Parametric EQ, De-esser, Leveler, True Peak Limiter, Noise Gate / Expander, Compressor, RNNoise Suppression, and DeepFilterNet Suppression. They run in series with the plugins.

- Every effect takes mono in and gives mono out.
- Keep floating-point headroom between effects. Do not clip inside the chain.
- Every built-in effect validates its parameters, smooths parameter changes, and reports its latency.
- Create and destroy effects off the audio thread.
- Global bypass skips the effects, but keeps capture, mixing, resampling, output, and monitoring.

### True Peak Limiter

- Detect inter-sample peaks with at least 4x oversampling, and use lookahead.
- Verify the detection against the ITU-R BS.1770 guidance.
- Never promise its ceiling for the whole output route, because later resampling and format conversion can make new peaks.

### Parametric EQ

- Follow the conventions of the Audio EQ Cookbook, with frequency warping.
- Validate every frequency below the Nyquist frequency.
- A change between Q and octaves must not change the response.

### De-esser

- Compare the sound above the frequency with the whole signal, so that the de-esser acts the same at every loudness.
- Split band lowers only the sound above the frequency, with a smooth shelf, and keeps the body of the voice.
- Add no latency.

### Leveler

- Measure loudness as ITU-R BS.1770 describes, with its K-weighting at 48 kHz.
- Keep pauses out of the measurement, and hold the gain during them, so that a pause never raises the room noise.

### RNNoise Suppression

- RNNoise processes 480 samples at a time, at 48 kHz.
- Make it work with every block size.
- Low latency removes the 480 samples that a frame waits to be collected only when every block is a multiple of 480 samples. It must give the same output as the normal mode, 480 samples earlier.

### DeepFilterNet Suppression

- DeepFilterNet3 processes 480 samples at a time, at 48 kHz, and delays them by 30 ms.
- Its inference allocates, so it runs on a worker thread of the effect. The audio thread passes the frames through bounded `rtrb` queues and never waits for the worker.
- Make it work with every block size. The output of a frame is due one block later, rounded up to whole frames, plus the headroom.
- A frame that the worker does not finish in time passes unprocessed, and the UI shows how long the unprocessed sound lasted.

### Plugins

- The chain hosts 64-bit VST2, VST3, and CLAP effect plugins from a file that the user selects. The app never scans folders. It refuses an instrument without an audio input.
- VST2 uses a custom implementation of the VST 2.4 ABI, because Steinberg no longer licenses its SDK and no maintained crate exists. VST3 uses the `vst3` bindings, and CLAP uses the `clap-sys` bindings.
- A plugin runs at 48 kHz with the block size of the route. The chain copies the mono block to each channel of the main input bus, and takes the mean of the channels of the main output bus.
- The app cannot make the code of a plugin real-time safe. The host side keeps the rules: preallocated buffers, parameter changes through preallocated lists, and a host callback that never allocates or locks while the plugin processes.
- Prepare activates a plugin off the audio thread. A block that comes while the plugin activates passes unprocessed. A plugin that fails to activate at the block size passes the signal unchanged, and the UI shows it.
- Reset keeps the state of a plugin, because suspending a plugin allocates.
- A plugin reports its latency after it activates. A CLAP plugin that asks for a restart, such as for a new latency, is prepared again.
- CLAP gives start and stop processing to the audio thread. The UI thread makes those calls only inside an activation, while the guard keeps the audio thread out, and the thread check of the host reports it as the audio thread meanwhile.
- Load, open the editor of, and unload a plugin on the UI thread. A removed plugin unloads only after the chain releases it.

## Verification

- Verify DSP code with measurement-based tests: tones, the Goertzel algorithm or zero crossings, and exact expected values. Never verify it by listening.
- Follow the rules in [CODE.md](./CODE.md#tests).

## Audio checklist

- [ ] The internal format stays 48 kHz mono Float32, and no text claims a format for the virtual microphone.
- [ ] The input device is never the virtual microphone of the selected cable.
- [ ] Code on audio threads allocates nothing, takes no lock, makes no blocking call, does no I/O or logging, and has bounded loops.
- [ ] Each audio thread flushes subnormal numbers to zero.
- [ ] Buffers are preallocated at route creation. Audio crosses threads only through bounded `rtrb` queues, and meters and parameters use atomics.
- [ ] A capture mode fallback is visible, and Exclusive is never overridden.
- [ ] The block size stays independent of the device buffers and the fixed sizes of effects, and no text calls it the total latency.
- [ ] Each output corrects clock drift with its own resampler.
- [ ] Latency is reported by its parts and measured, never promised.
- [ ] Each built-in effect is mono in and mono out, keeps headroom, validates and smooths its parameters, and reports its latency.
- [ ] Each plugin is activated off the audio thread, loads and unloads on the UI thread, and gets its parameter changes without an allocation or a lock on the audio thread.
- [ ] Global bypass keeps capture, mixing, resampling, output, and monitoring.
- [ ] Each DSP change has measurement-based tests with exact expected values.
