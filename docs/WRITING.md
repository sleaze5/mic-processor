# Writing

These rules apply to all text in the project: UI text, notifications, errors, logs, comments, commits, pull requests, issues, release notes, and documents. They are based on ASD-STE100 Simplified Technical English. Other documents add rules for one kind of text:

- Names and comments in code: [CODE.md](./CODE.md)
- Commits, pull requests, and issues: [GIT.md](./GIT.md)

## Shorten every text

Verbose text is a defect. After you write a text, read it again and ask: "Can I say this with fewer words?" If yes, rewrite it and ask again. Stop when each word is necessary.

- Remove words that repeat the label, the heading, or the context. Under the heading "Block size", write "10 ms at 48 kHz", not "The block size is 10 ms at 48 kHz".
- Remove filler: "please", "simply", "just", "currently", "successfully", "in order to", "at this time", "note that", and "make sure to".
- Remove a sentence that tells the reader what they already know or can see.
- Use one sentence when one sentence is enough, and a label when a label is enough.
- Use the shorter word with the same meaning: "use", not "make use of", and "can", not "is able to".

Remove words, not information. A short text that loses a term, a number, or a cause that the reader needs is wrong.

## Tone

Write like a precise, friendly expert who respects the reader's time.

- Be precise, not dumbed down. Name the exact problem with the correct term: "The input device is not connected", not "Something went wrong with your microphone".
- Be simple. A new user must understand the text without help. Explain a term only when the user must act on it.
- Be friendly. Use a calm, direct voice. Say what happened and what to do. Do not blame, apologize, joke, or alarm.
- Keep the exact value, limit, format, or setting name that an advanced user needs. A new user can skip it, but must not need it to understand the text.
- Write to the user as "you" only when the text tells the user to do something or is about their own settings.

## Words

- Use the [Glossary](#glossary) term for each concept that it names. Each term has one meaning, and each meaning has one term.
- Do not use a word that the glossary lists after "Not:" for that meaning, even when Windows or a crate uses it.
- When a text needs a concept that the glossary does not name, add the term to the glossary in the same change.
- Give an action the glossary verb in every place: the button, the menu item, the dialog, the progress label, the notification, the error, the log, and the comment.
- Use common words. Write "use", not "utilize", "start", not "initiate", and "help", not "facilitate".
- Use a word only as one part of speech. Do not use a noun as a verb, such as "to cable a microphone".
- Use a verb to say what something does. Write "check the format", not "perform a check of the format".
- Do not use phrasal verbs, such as "set up", "carry out", or "find out", unless the glossary names them, such as "Turn on". Write "configure", "do", or "find".
- Do not use slang, idioms, jokes, or figures of speech.
- Do not use vague words, such as "stuff", "things", "various", "some", "handle", "deal with", or "etc.". Name the items.
- Keep a noun cluster to 3 words at most. Write "the latency of the output device", not "the output device buffer latency".

## Sentences

- Write one idea in each sentence.
- Keep an instruction to 20 words at most, and a description to 25 words at most.
- Use the active voice. Write "Windows removed the input device", not "The input device was removed".
- Use the simple present, the simple past, or the simple future. Do not use "-ing" forms as verbs, except in progress labels such as "Saving…".
- Keep "the", "a", and "this". Only labels, headings, and button text may drop them.
- Do not use contractions or exclamation marks. Use US spelling, such as "canceled".
- Write a number with digits and its unit, such as "10 ms" or "48 kHz".
- Do not use semicolons, em dashes, or parentheses for a second idea. Write a second sentence.

## Capitalization

Use sentence case by default: capitalize only the first word and the words that are always capitalized. Keep every name in its own case.

Kinds of text:

- Use sentence case for UI text: buttons, menu items, headings, labels, descriptions, tooltips, notifications, placeholders, and options, such as "Remove effect" and "Channel mix".
- Use title case only for the names of the effects and the capture modes, as [AUDIO.md](./AUDIO.md) writes them, such as Parametric EQ and Shared Raw.
- Use sentence case for document headings, commit messages, and the titles of pull requests and issues, such as "Add the noise gate".
- Start each sentence of a comment or a document with a capital letter. When a sentence starts with a code name, keep the case of the name.
- Write log messages in lowercase, except names such as WASAPI and VB-CABLE, as in "could not open the input device".

Words:

- Capitalize a glossary term only at the start of a label or sentence, as in "Profiles" and "Delete profile". Keep the capitals of a term that the glossary writes with one, such as On and Off.
- Keep the capitals of proper nouns, such as product, service, and brand names: Sleaze's Mic Processor, Windows, WASAPI, VB-CABLE, CABLE Input, CABLE Output, and Zed. A proper noun keeps its capitals in a sentence-case label, as in "Open Windows Sound settings".
- Write acronyms and initialisms in capitals, such as ID and EQ. Write units in their standard case, such as Hz, kHz, ms, s, dB, dBFS, dBTP, and LUFS. [CODE.md](./CODE.md#naming) gives the case of acronyms in code names.
- Write user-provided text and device names exactly as the user or Windows stores them.
- Write code names, file names, and technical values in their exact case, such as `endpoint_id`, `settings.json`, and `AGENTS.md`.

## Instructions

An instruction tells the reader to do something, such as a recovery step in an error or a step in a document.

- Start the instruction with a verb in the imperative, such as "Select an input device."
- Write one instruction in each sentence. Join two actions only when the reader must do them at the same time.
- Put a condition before its instruction: "If no cable is installed, install VB-CABLE."
- Write steps that must happen in order as a numbered list.
- Put a warning before the step that it applies to. Start it with the command, then give the reason: "Do not close the app. The profile is not saved."

## Descriptions

A description tells the reader what something is or does, such as a setting description, a doc comment, or a pull request description.

- Put the most important information first.
- Write one topic in each paragraph, with at most 6 sentences.
- Use a list for 3 or more parallel items.
- Say what something does and why. Do not say how the code does it.

## UI text

UI text must be clear to a user who does not know how the app works, and precise enough for a power user. [DESIGN.md](./DESIGN.md) gives the rules for the UI.

- Name the thing that the user sees, not how the app does it. Write "Could not open the input device", not "The audio client returned an error".
- Keep the exact detail that a power user needs to act: the format, the block size, the device name, or the setting name.
- Do not show internal terms: function names, HRESULT codes, error text from code, or API names.
- Use a technical term only when it is in the glossary or when the user needs it to act, such as dBTP.
- Keep labels to a few words and descriptions to one sentence.
- Start a button label or menu item with a verb. Name the object when the context does not make it clear.
- Name the main action of a dialog with a verb and an object, such as "Delete profile". Do not use "OK" or "Yes".
- Give an action the same words in the button, the progress label, and the result, such as "Delete profile", "Deleting…", and "Profile deleted". A menu item and the dialog that it opens use the same words.
- Write a loading label as "Loading" with the noun, such as "Loading profiles…".
- Use the ellipsis character "…" only at the end of a progress label, and never three periods. Do not use it in button labels, menu items, placeholders, examples, or truncation markers.
- Separate inline facts with " · ", and put ":" before a detail, such as "Block size: 480 samples". Do not use " - " as a dash. Write "and", not "&".
- Write the first line of a tooltip as a name without a final period, and the text below it as full sentences.

### Errors and notifications

- Write an error as "Could not" with a verb and the thing that failed, then the recovery, such as "Could not open the output device. Try again."
- Use the recovery phrases "Try again." and "Try again later.". Use a specific instruction when it helps more, such as "Select another output device."
- Give each notification a short title and one sentence.
- Title a result in the past tense, such as "Profile saved".
- Title a failure with the noun and "not" with the past participle, such as "Profile not saved".

## Logs

Logs are for developers and advanced users. They can be more technical than UI text. [ARCHITECTURE.md](./ARCHITECTURE.md#logging) says how to log, and [Capitalization](#capitalization) gives the case of log messages.

- Write a failure as "could not" with a verb and the thing, such as "could not open the input device". Write a result in the past tense, such as "route started".
- Keep the message short. Put details and technical terms, such as HRESULT codes and Rust error text, in fields.

## Documents

These rules apply to `AGENTS.md` and every file in `docs/`.

- Give rules, and point to the code for its details, as [CODE.md](./CODE.md#self-documenting-code) describes.
- State each rule once, in the document that owns its topic. Link to it from other documents instead of repeating it.
- Start with a `#` title and one paragraph that says what the document covers and links to related documents.
- Use `##` for sections and `###` for subsections. Do not use deeper headings.
- Use only paragraphs, lists, numbered lists for ordered steps, checklists, links, inline code, code blocks, and italics. Do not use tables, bold text, HTML, quotes, or callouts.
- Write files, paths, commands, code names, and values in inline code.
- Indent a nested list by 4 spaces.
- Start an editable list with the italic line that [AGENTS.md](../AGENTS.md#changing-the-documentation) gives.
- End the document with its checklist, named after the document, such as "Code checklist". Write each item as a short statement that is true when the change is correct.

## Glossary

_Editable list: keep its entries current without confirmation, as [AGENTS.md](../AGENTS.md#changing-the-documentation) describes._

Each entry gives a term and its meaning. The words after "Not:" must not name that meaning.

### App and devices

- app: Sleaze's Mic Processor. Not: application (in UI text), program, tool.
- input device: The capture endpoint that the app captures, usually a physical microphone. Not: source, mic (in UI text), recording device (for the input).
- output device: The playback endpoint that the app renders the processed signal to, usually the input side of a cable, such as CABLE Input. Not: sink, destination, playback device (for the output).
- virtual microphone: The recording endpoint of the cable that other apps select, such as CABLE Output. Not: cable output (as a generic term), loopback.
- cable: A virtual audio device whose output device passes audio to its virtual microphone, such as VB-CABLE. Not: virtual device, loopback.
- endpoint: In code and documents only: a Windows Core Audio render or capture endpoint with a stable endpoint ID. In UI text, write "device". Not: device (in code for an endpoint).
- default microphone: The recording device that Windows uses by default for a role. Not: default recording device (in UI text).
- monitor device: The playback device for monitoring. With Default, it is the default playback device of Windows.
- volume: The gain that Windows applies to a device, or the gain of monitoring, from 0% or -60 dB to 100% or 0 dB. Not: level (for a volume), loudness.

### Route and engine

- route: The path from the input device through the engine to the output device. Not: pipeline (in UI text), graph.
- engine: The real-time audio code of the app. In UI text, the status names its state. Not: backend, server.
- capture mode: How the app opens the input device: Shared, Shared Raw, or Exclusive. Not: share mode, access mode.
- queue: The processed audio that waits between the capture and render threads. Not: buffer (for the queue), FIFO.
- underrun: The output found the queue empty.
- overrun: The capture side found the queue full.
- clock drift: The speed difference between two device clocks. Not: skew, sync error.
- latency: The delay from the microphone to the virtual microphone, or the named part of it.

### Samples and signals

- sample: One value of one channel.
- frame: One sample of every channel at one time. Not: sample (for a multichannel frame).
- block: The samples that the effect chain processes at once. The block size is their count. Not: buffer (for a block), chunk, frame (for a block).
- channel mix: The percentage weights that mix the input channels into mono. Not: downmix, pan, balance.
- signal tap: One of the 2 points that the UI shows: the mixed input and the processed output. Not: probe, scope.
- waveform: The picture of a signal tap over time. Not: graph, oscilloscope.
- spectrum: The picture of a signal tap over frequency: the level of each frequency. Not: analyzer, FFT, EQ (for the picture).
- spectrogram: The picture of a signal tap over time and frequency, with the level as a color. Not: waterfall, sonogram, heat map.
- peak, dBFS, dBTP, gain reduction, and SNR: As in audio engineering.
- loudness: The level as the ear hears it, in LUFS, as ITU-R BS.1770 measures it. Not: volume (for loudness).

### Processing

- effect: One of the nine built-in processors, or a plugin in the chain. Not: filter (for an effect), module.
- plugin: A VST2, VST3, or CLAP effect from a file that the user adds to the chain. Not: VST (alone), extension, add-on.
- VST2 and VST3: The plugin formats, as Steinberg names them. Not: VST 2.4, Vst3.
- CLAP: The open plugin format, written in capitals. Not: Clap, CLAP plugin format.
- editor: The window of a plugin, which the plugin draws. Not: GUI, UI (for the window).
- chain: The ordered effects. Not: rack, graph, pipeline.
- category: A group of effects with the same purpose in the Add effect menu, such as Dynamics. It never sets the order of the chain. Not: type, family, section.
- processing: The state in which the chain runs. When processing is off, the chain is bypassed.
- monitoring: The app plays the processed signal on a monitor device, so that the user can listen to it. Not: listening, sidetone, loopback.
- profile: A saved set of sound settings. Not: preset (for a user profile), config.
- preset: A built-in set of parameter values for one effect. Not: profile (for a preset), template.
- settings: The app options that are not part of a profile.
- shortcut: A key combination that runs an action from any app, such as Ctrl+Shift+M for Mute. Not: hotkey, keybind, keyboard shortcut.
- pane: The part at the side of the window with the devices and the app options. In documents and code only. Not: sidebar, dock, panel.
- tooltip: The small box that explains the part under the pointer or with the keyboard focus. In documents and code only. Not: hint, help area, popover.
- status bar: The line at the bottom of the window with the state of the route. In documents and code only. Not: footer, dock.
- notice: A message in the window that the user should act on or know. Not: banner, alert, toast.

### Actions

- Select: Mark an option or a device. Not: choose, pick.
- Turn on and Turn off: Change a switch. The states are "On" and "Off". Not: enable, disable, toggle.
- Add: Put an effect or a plugin into the chain. Not: insert, load (for a plugin).
- Try again: Load a plugin that did not load. Not: retry, reload.
- Remove: Take an effect out of the chain, or a shortcut off its action. Not: delete (for an effect), clear.
- Record: Read the next key combination as a shortcut. Not: bind, assign.
- Move up and Move down: Change the position of an effect in the chain.
- Expand and Collapse: Show or hide the controls of an effect, or the parts of the latency. Not: fold, open (for an effect).
- Mute and Unmute: Send silence to the output, and keep the input device, the output device, and the virtual microphone muted at zero volume in Windows, or undo it and restore the volume of each. Not: silence, turn off (for the output).
- Bypass: Skip an effect or the whole chain while it stays in place. Not: disable, mute.
- Save: Keep a profile or a setting in a file. Not: store, persist (in UI text).
- Create: Make a new profile. Not: new (as a verb), make.
- Duplicate: Create a copy of a profile.
- Cancel: Close a form without a change.
- Rename: Give a profile a new name. Not: change name, edit name.
- Delete: Permanently erase a profile. Not: erase, destroy, remove (for a profile).
- Export: Save profiles as JSON in a file or on the clipboard, so that the app can import them on any computer. Not: back up, share.
- Import: Add the profiles of an export. Not: load, restore.
- Copy and Paste: Move an effect or profiles as JSON through the clipboard, as Windows names it.
- Dismiss: Hide a notice. Not: close (for a notice).
- Refresh: List the devices again. Not: reload, sync, update (for devices).
- Set as default microphone: Make a device the default microphone of Windows.
- Freeze: Hold the volume or the mute of a device in Windows, so that the app sets it back each time another app or Windows changes it. Not: lock, keep.
- Open: Show a window or Windows Sound settings. Not: view, launch (for a window).
- Reset: Set a parameter, or every parameter of an effect, back to its default. For a profile: remove every effect. Not: clear.
- Exit: Stop the app from the tray menu, as Windows tray menus name it. Not: quit, close (for the app).
- Check: Test something against a rule that the user sees. Use it in UI text. Not: validate, verify.
- validate: In code only: test input from the UI or a file against format rules before use. Never use it in UI text. Not: check (for input rules in code).

## Writing checklist

Check each text that the change adds or changes. If an item fails, rewrite the text.

- [ ] Each concept uses its glossary term, and no word after "Not:" names that meaning.
- [ ] A concept that the glossary does not name has a new glossary entry.
- [ ] Each action has the same verb in each place.
- [ ] No word has a more common alternative. No slang, idioms, vague words, or phrasal verbs that the glossary does not name.
- [ ] No noun cluster has more than 3 words.
- [ ] Each sentence has one idea, uses the active voice and a simple tense, and keeps its articles.
- [ ] Instructions have 20 words or fewer. Descriptions have 25 words or fewer.
- [ ] Conditions come before their instructions. The most important information comes first.
- [ ] No contractions, exclamation marks, parentheses for a second idea, semicolons, or em dashes. US spelling. Numbers as digits with units.
- [ ] Each text uses the case that [Capitalization](#capitalization) gives, and each name keeps its own case.
- [ ] You read the text again, and no word can go without the loss of a fact or of clarity.
- [ ] Each fact that the reader needs to act is still there, such as a device name, a format, a limit, or a recovery step.
- [ ] The text is precise, simple, and friendly. It names the exact problem and does not blame, apologize, or alarm.
- [ ] UI text is clear to a new user, precise for an advanced user, and shows no internal terms.
- [ ] The text follows the rules for its kind: [UI text](#ui-text), [Logs](#logs), [Documents](#documents), [CODE.md](./CODE.md#comments), or [GIT.md](./GIT.md).
