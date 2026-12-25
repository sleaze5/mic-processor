# Design

This file gives the core ideas, the design standards, and the conventions of the UI: visual design, interaction, accessibility, and motion. Write UI text as [WRITING.md](./WRITING.md#ui-text) describes. [ARCHITECTURE.md](./ARCHITECTURE.md#modules) says where UI code goes.

The app is a precise tool for people who like to tune their sound. It is black and dark gray, compact, and sharp, its text is white and gray, and green is its only accent. The window works like a workbench: the devices are at the sides, the signal and the chain are in the middle, and each effect is a row that expands to its controls. It never has the complexity of a DAW, and it copies neither another app nor the default look of Windows.

When this file does not cover a case, copy the closest existing pattern in the app. If no pattern fits, follow the description above and the [Design principles](#design-principles), and name the new pattern in the change summary.

## Design principles

Design the interface as one system. Take every value from the theme, and judge every change against the full window. These principles tell you how to apply the rules and how to decide cases that the rules do not cover. If a principle and a rule conflict, obey the rule.

1. Signal first: The plots and the meters get the strongest contrast after the values that the user sets. Everything else is quieter.
2. Technical, not decorative: Lines, numbers, and small pictures carry information. Do not add an ornament that only looks technical, a gradient, a glow, or a decorative shadow.
3. Calm at first, complete on demand: Show the state of everything at once, and every control one click away. An effect is a row until the user expands it. Presets, the actions on an effect, and the effects that the user can add are in menus. Show each fact once, and leave space between the parts.
4. Geometric harmony: Derive each inset, border width, and proportion from adjacent elements. A part inside another one has a smaller radius.
5. Optical precision: Align to perceived edges and visual weight, not to bounding boxes. Align adjacent text on one baseline. Balance icon size and stroke against adjacent text.
6. System-wide consistency: Use one spacing scale, type scale, set of color roles, and set of radii. A one-off value is a defect. Give a role the same appearance and behavior everywhere.
7. Interaction craftsmanship: Show clear cause and effect. Give feedback immediately and in proportion to the action.
8. Quality control: Inspect each change at the real window size and in a 2× screenshot, and complete the [Design checklist](#design-checklist).

Each component extends the system. Do not optimize one component at the cost of the full window.

## Theme

- Take every value from `src/ui/theme.rs`: colors, fonts, text sizes, sizes, and radii. The space between elements takes the rem steps of GPUI. Do not write another literal value in a component.
- Name each theme value by its role, such as `text_muted` or `field_border`, never by its look, such as `green`.
- Add a theme value only when parts share it or a rule needs it. A value that only one module uses is a named constant in that module.
- When a color is near its contrast minimum, a comment on it gives the minimum that it keeps.

## Design standards

These standards give the scales of the theme and the states of every component. The [UI conventions](#ui-conventions) say where to use each one.

### Type

- The font is Geist, which the executable contains, so the app looks the same on every computer. The weights are Regular for text, and Medium for a heading, a name, and the value of a number.
- `TEXT_BODY` is for almost everything. `TEXT_SMALL`, 12 pixels at 100%, is for a unit, a description, a plot label, a tooltip, and the status bar. No text is smaller.
- All digits have the same width, so that a number does not move while it changes.
- The rem is 16 pixels times the text size of Windows, and every length is in rems, so the whole window follows the text size. Only lines and marks of 1 to 7 pixels are in pixels.
- Make hierarchy with the weight and the color step, not with more sizes.

### Color roles

- Surfaces: `window_background` for the window, `field` for a value that the user can change, `plot_background` for plots, and `menu_background` for a menu and a tooltip.
- Rows: `row_hover`, `row_selected`, and `row_pressed`, each one step lighter.
- Lines: `separator` between the parts of the window, `field_border` around a field and an option, and `menu_border` around a menu.
- Text: `text` for content and for what is selected, `text_muted` for a label and for what is not selected, and `text_low` for a unit, a detail, and a value without an effect now.
- Status: `accent` for on and good, `warning` for a state to act on, and `danger` for Muted.
- Signal: `input_signal` and `accent`, each with a dim step, only for the plots and the meters of the mixed input and the processed output.
- Every text color keeps 4.5:1 against each surface that it sits on, also on `option_selected` and in an effect that is off.

### Spacing, size, and shape

- Space with the rem steps of GPUI: 1 for 4 pixels, 1.5 for 6, 2 for 8, 2.5 for 10, and 5 for 20 between columns. The edges of a pane use `PANE_PADDING`.
- `CONTROL_HEIGHT` is the height of a field, an option, a button, and the target of a switch. Each target is at least 24 by 24 pixels.
- Use `RADIUS` for a field, a button, and a menu, and `RADIUS_SMALL` for a part inside them. Panes and rows have square corners. Nothing is a circle or a pill.
- In a pane, use `PANE_ROW_GAP` between rows, and `SECTION_TOP_PADDING` and `SECTION_BOTTOM_PADDING` around a section.
- Separate parts with a line of 1 pixel. The last section of a pane has none. Do not put a part on a card. Only a menu and a tooltip have a shadow, because they lie over other parts.

### States

Every interactive building block shows each state that applies to it, in the same way everywhere.

- Rest: `field` with `field_border` for a field, `field_border` alone for an option and a button, and no fill for a row, an icon button, and an action in a bar.
- Hover: `field_border_hover` for a field, an option, and a button, and `row_hover` for a row.
- Keyboard focus: a ring in `text`, as [Controls](#controls) says.
- Selected: `option_selected` with `option_selected_border` for an option. `row_selected` with a bar in `accent` for a profile, at the bottom edge of a tab and at the left edge of a row. All of them get the color `text`.
- Active: `accent` around the field that the user drags or types into, with `field_changing` as its fill.
- On: `accent` in the frame and the block of the switch, with the block on the right. `danger` replaces it for Mute.
- Disabled: `INACTIVE_OPACITY` and a tooltip that says why. It takes no input.
- Without an effect now: `text_low` for the label and the value, and a gray track. The user can still change it, and its help says when it acts.
- Off: an effect or a band that is off keeps every control, slightly dimmed. The level of an effect that is off is Off.
- Warning and error: a `notice` with the warning icon and its recovery action, or `toned_text` below the part.
- Empty: one line that says what is missing and how to add it.

### Responsive layout

- The window opens at 1364 by 744 pixels times the text size of Windows, a ratio of 11:6, and keeps the ratio when the monitor is smaller.
- From `THREE_COLUMNS_MIN_WIDTH`, the input and the app are in the left pane, and the output, monitoring, the block size, and the latency are in the right pane. From `TWO_COLUMNS_MIN_WIDTH`, one pane holds all of them. Below it, the whole window is one column in the order of the signal.
- The signals and the title of the effects stay above the effects while the window is higher than `FIXED_SIGNALS_MIN_HEIGHT`. Below `FIXED_BARS_MIN_HEIGHT`, the profile bar and the status bar of a window with one column scroll with the content.
- The parameters of an effect take as many columns as fit, and the level in its row gets shorter in a narrow window.
- The window is at least 560 by 560 pixels times the text size of Windows, but never larger than the monitor allows.
- Test each change at the minimum size, at the default size, at a wide size, and at 150% and 200% text size of Windows. No text may clip or overlap, and nothing may scroll sideways.
- Truncate a long name in one line instead of wrapping it into a control, and give the full name in its tooltip.

### Navigation and interaction

- Tab and Shift+Tab move through the controls in visual order. The focus shows only after a key press, and the content scrolls to keep it in view.
- An action never depends on hover alone. A tooltip only explains, and the same action has a visible control.
- Nothing in the window changes because the pointer passes over it, except the hover state of a part. A tooltip shows only after the pointer rests on a part for `HELP_DELAY`, stays in its place, and goes away when the pointer leaves the part or the user clicks it. No other part repeats its text.
- A tooltip shows what a part does in one or two short sentences, with its range and default below. An icon-only button and an icon in place of a label show at least their name. A control whose label says everything has no tooltip.
- A graph or a plot that the user works in has no tooltip, because it would cover the values. Its explanation is at the control or the label that belongs to it.
- After Tab, the tooltip of the control with the focus shows after the same time, with its keys. The next key press hides it.
- A pointer gesture has a control that does the same: the nodes of the EQ graph have the table of bands, a drag of a number has the arrow keys and typed digits, and a drag of an effect has Move up and Move down in its menu.
- The tray menu moves with Up and Down and closes with Escape.

## UI conventions

### Color

- Green is the only accent. It marks what is on, what the user changes at the moment, and the processed output. Do not use it for decoration, and do not add another accent.
- Show the mixed input in gray and the processed output in green, in every plot and meter. Show the output in gray while it is muted, because green is what others hear.
- Use the warning color only for a state that the user should act on or know.
- Use the danger color only for Muted. While muted, show the volume and the mute of each device in Windows without input, because Mute holds them.

### Layout

- The title bar has the name of the app, Processing, Mute with its shortcut, and the window buttons. Its free space moves the window.
- The profile bar has each profile as a tab and every action on the selected one. A form opens in a row below it. Never open a dialog.
- The signals are a plot between the level meters of the mixed input and the processed output.
- The effects are rows in their order. A click on a row expands or collapses it, and Expand all shows the controls of every effect. They are collapsed when the window opens, so that the whole chain is in view, and a new effect is expanded.
- One menu, Add effect, adds a built-in effect, a plugin, or a copied effect. Each option has its icon, one line about what it does, and its category.
- A section of a pane has a title, with one fact or one control at its right edge, and rows below it. Every row has the same columns: an icon, the control, and an icon button for the action on it. Build each row with `pane_row`, so that all edges align.
- In a pane, the icon replaces the label. Use words only for a switch without another control in its row, a button, and a value.
- A choice in a pane is a select when its options need a description or do not fit in one row.
- A warning in a pane is one short line below its row. Its tooltip gives the reason and the recovery.
- The latency shows its total and a bar with its parts. It expands to a row for each part and the clock drift.
- The status bar has the state of the route, the dropouts, the processor usage, and the periods of the devices.
- A tooltip never holds the only copy of a warning.

### Effects

- Give each effect a row with its grip, its icon, its name, its output level, its switch, and its menu, in the same columns for every effect. The menu has Move up, Move down, Copy effect, Reset effect, and Remove effect. An action that cannot act now is disabled and says why.
- An expanded effect also shows its preset in the row. The select shows Custom when the values match no preset.
- Show every parameter that a built-in effect has. Put the parameters that act on the same thing in one group, with the same group names and order in every effect: Curve or Level, Timing, Detection, Output.
- Show the graph of an effect to the left of its parameters, with its meters below the graph. Without a graph, the meters are above the parameters.
- The Parametric EQ shows its response with a node for each band, and a table with one row for each band and every value in it.
- A plugin shows its format, its full path, Open editor when it has an editor, and a field with the text of the plugin for each of its first 128 parameters. Its editor shows the rest. A plugin that does not load shows why, with Try again.

### Controls

- A number is a field. A drag to the left or right changes it, a click or Enter starts typing, and an arrow key moves it by 1% of its range, or by 0.1% with Shift. Page Up and Page Down move it by 10%, Home and End to its limits, and Delete resets it. The track of the field shows where the value is in its range, and starts at 0 when the range has negative values.
- Reset appears next to the label of a number that differs from its default, and never moves another part.
- A volume of a device in Windows has its mute as the icon in front of it, and Freeze as the lock after it. The lock is closed and green while the app holds something. It opens a menu with one lock for the volume and one for the mute state.
- A choice of a parameter shows each option as a button, with a picture when a picture says more than the word. A device is a select.
- A select opens on Enter, Space, or an arrow. Arrows, Home, and End move in its menu, Enter selects, and Escape closes it. A click on the selected option changes nothing. A menu whose options have locks stays open after a click, so that the user can switch each of them.
- The ring of the keyboard focus is `FOCUS_RING_WIDTH` wide and never moves the control. It stands around a control, and inside a row or a part of a field. Show it only after the user pressed a key. A field that the user types into shows its caret instead.
- Drag shows a preview under the pointer and a line where the effect lands.
- An edit applies to the sound at once and saves itself, so no Save button exists. Ask for a confirmation only before an action that removes every effect or a profile.
- A notice says what happened, and has a button for its recovery. The user can dismiss the result of an action.

## Native UI

The user must never see UI that looks like a default Windows dialog or control. Everything in the window must look designed as part of the app.

- Draw the title bar in GPUI, with the app name, Processing, Mute, and the window controls. Hide the title bar of Windows. Mark the drag area and the minimize, maximize, and close buttons as window control areas, so that Windows keeps snap layouts and the resize edges.
- After the window opens, keep every interaction inside the GPUI UI. Do not show Windows message boxes, dialogs, context menus, or tooltips.
- Build every control, such as a button, a select, a slider, or a switch, from the building blocks in `src/ui/`. Do not use native controls.
- Only these native surfaces are allowed: the tray icon with its tooltip and its crossed-out version while muted, the muted badge on the taskbar button, file dialogs, Windows Sound settings when the app opens them as a fallback, and the editor window of a plugin, whose content the plugin draws.
- The editor window of a plugin opens on the monitor of the window of the app. It passes the scale of its monitor to a VST3 or CLAP editor, and when it moves to a monitor with another scale, it passes the new scale and fits the size of the editor. A VST2 editor reads the scale itself.

## Building blocks

_Editable list: keep its entries current without confirmation, as [AGENTS.md](../AGENTS.md#changing-the-documentation) describes._

- `src/ui/mod.rs`: the window, its state, its open menu, and the refresh of the route, the tray, and the frames.
- `src/ui/layout.rs`: which parts stand side by side, which scroll, and the scroll to an effect.
- `src/ui/still_part.rs`: `still`, which reuses a part of the window while only the levels change, and draws it again after each change.
- `src/ui/theme.rs`: the colors and the sizes, which follow the text size of Windows.
- `src/ui/assets.rs`: the font Geist and the icons of the effects, the EQ shapes, and the actions, from `assets/`.
- `src/ui/keyboard.rs`: `Control`, the base of every interactive building block, with its role and name for screen readers, its help, keyboard focus, the focus ring, and the scroll position that keeps the focus visible.
- `src/ui/help.rs`: `Help` with the text of a control, its tooltip at the pointer and at the keyboard focus, and `Explained` for a readout or a label that explains itself.
- `src/ui/controls/`: `button`, `primary_button`, `icon_label_button`, `icon_button`, `disabled_icon_button`, `icon_menu_button` for an icon that opens a menu, `icon_switch` for an icon that switches a state, `expander` for a chevron that shows or hides rows, `text_button` for an action in a bar, `switch`, `colored_switch`, `option_button` in an `options_row`, `inactive_option_button`, `icon_option`, `disabled_control` with a tooltip that says why, `field_face`, `select_field`, `with_menu` for a control that opens a menu, `selection_bar`, `follow_drag` for a part that follows the pointer, `before_press` for a press anywhere in the window, `section` with `pane_row`, `row_icon`, and `warning_row` for the panes, `property_row` for a label with its control, `heading`, `measurement` for a number with its unit, `muted_text`, `small_text`, `toned_text`, `notice`, and `scroll_indicator`.
- `src/ui/title_bar.rs`: the name of the app, Processing, Mute with its shortcut, and the window buttons.
- `src/ui/profile_bar.rs`: the tabs of the profiles and their actions.
- `src/ui/profile_forms.rs`: the forms that rename, reset, delete, import, and export profiles.
- `src/ui/status_bar.rs`: the state of the route, the underruns and overruns, the processing load, the processor usage, the periods of the devices, and the notices above the panes.
- `src/ui/signal_view.rs`: the waveform, the spectrum, or the spectrogram between the level meters of the mixed input and the processed output, with the switch between them, the Mixed input switch, the signal tap of the spectrogram, and the loudness.
- `src/ui/effect_list.rs`: the title of the effects with Expand all and the Add effect menu, the list of the effects, and which of them are expanded.
- `src/ui/effect_section.rs`: one effect with its row, its preset, the menu of its actions, and its meters, graph, and parameters while it is expanded.
- `src/ui/effect_meters.rs`: the output level in the row of an effect, and its gain reduction, voice probability, SNR, gain, or loudness, with the state of a model that loads, fails, or comes late.
- `src/ui/effect_drag.rs`: the preview of an effect while the user drags it, and the line where it lands.
- `src/ui/parameter_controls.rs`: the parameters of a built-in effect in groups, the help of each one, and the status of a parameter that depends on another setting.
- `src/ui/value_field.rs`: the field of a number, with drag, arrow keys, typing, and Reset.
- `src/ui/text_field.rs`: a field for one line of text, such as the name of a profile.
- `src/ui/equalizer_graph.rs`: the response of the Parametric EQ, with a node for each band that the user drags.
- `src/ui/equalizer_table.rs`: the row of each band with its switch, type, frequency, gain, width, and slope, Add band, the range of the graph, and the output gain.
- `src/ui/transfer_curve.rs`: the output level for each input level of the compressor and the gate, with a mark at the current input.
- `src/ui/plugin_section.rs`: the content of a plugin, with its path, Open editor, its parameters, and the notice with Try again when it does not load, and the selection of a plugin file.
- `src/ui/input_pane.rs`: the input device, the capture mode with its fallback warning, Open Sound settings, and the menu of every device.
- `src/ui/windows_microphone.rs`: the volume and the mute of a microphone in Windows, the menu of Freeze with its two locks, all without input while muted, and the default roles of the virtual microphone with Set as default microphone.
- `src/ui/channel_mix.rs`: the channel mix with its presets and the weight of each channel.
- `src/ui/output_pane.rs`: the output device, the virtual microphone, monitoring, and the latency with the block size, its parts, and the clock drift.
- `src/ui/app_settings.rs`: the mute shortcut, Start with Windows, and the version with the update check.
- `src/ui/mute_shortcut.rs`: the recorder of the mute shortcut, which gives the shortcut to the keyboard hook.
- `src/ui/update_check.rs`: Check for updates, its result, and Download with the tag of a newer release, which opens its release page.
- `src/ui/tray_menu.rs`: the menu of the tray icon, with the levels, Mute, Processing, Monitoring, the profiles with the icons of their effects, Start with Windows, Open window, and Exit.
- `src/ui/mute_overlay.rs`: the overlay that shows Muted or Unmuted, centered three quarters down the screen, for a moment after each change, above other windows, without the focus, and without taking clicks. A change while it shows hides it briefly first.
- `src/ui/meter.rs`: the level bar and the level column with the RMS level, the peak, and the held peak, the decibel scale, and the bars of gain reduction, of a value with its threshold, and of a gain from the middle.
- `src/ui/plot_axes.rs`: the axis labels of the plots, the time grid, and the line through the pointer with the values under it.
- `src/ui/playhead.rs`: the smooth scrolling of the waveforms and the spectrogram.
- `src/ui/waveform.rs`: the waveforms of both signal taps over each other for the last 5 seconds, one column per device pixel, on a decibel scale with grid lines for each second and level, and the levels of the time under the pointer.
- `src/ui/spectrum.rs`: the spectra of both signal taps over each other from 20 Hz to 20 kHz, with the held peaks of the processed output, on a logarithmic frequency scale with grid lines, and the levels of the frequency under the pointer.
- `src/ui/spectrogram.rs`: the spectrogram of one signal tap for the last 5 seconds, on a logarithmic frequency scale, in a color ramp from the plot background through the color of the signal tap to the text color, and the level of the frequency and the time under the pointer. It builds an image for each 64 columns once, and only the newest image again.
- `src/ui/frequency_scale.rs`: the logarithmic frequency axis from 20 Hz to 20 kHz of the spectra, the spectrogram, and the response of the Parametric EQ, with its grid lines.
- `src/ui/formats.rs`: the short texts of formats, periods, and durations.

## Honest UI

- Never show simulated data. Waveforms, meters, and statuses show the real state of the engine.
- Show latency and formats as [AUDIO.md](./AUDIO.md#latency) describes.
- Show an exact technical fact, such as a period, a latency part, a dropout count, or a stream format, next to the part that it describes, or in its tooltip.

## Accessibility

- Give all text a contrast ratio of at least 4.5:1 against its background. A disabled control is the only exception.
- Give meaningful indicators, such as meters, the frame of a switch, the track of a number, and the focus ring, a contrast ratio of at least 3:1 against their background.
- The frame of a field or a button may have less contrast, because its text, its track, or its icon names it.
- Do not dim a control that the user can still use below the contrast of its text.
- Do not rely on color alone. Pair semantic color with text, an icon, or another cue.
- Make every action available from the keyboard. Keep a visible focus indicator, and keep the focus order the same as the visual order.
- Give every drag reorder an accessible alternative: Move up and Move down.
- Keep every target at least 24 by 24 pixels, or that far from the next target.
- Give each control a role, a name, and its state or value, so that a screen reader can read and change it. `Control` asks for the role and the name.
- Give lengths in rems, so that they follow the text size of Windows.

## Motion

- Change states at once, with no transition. A hover, a press, a selection, and a menu that opens are instant, because the user repeats them many times.
- Do not use bounce, spring overshoot, slow fades, or decorative loops.
- The only continuous motion is real meters, waveforms, and spectra. They show the signal, so they keep moving when Windows turns off animation effects.
- If a transition becomes necessary, keep it under 200 ms with an ease-out, take its duration from the theme, and skip it when Windows turns off animation effects.
- Draw about 60 frames each second at most, and about 30 while another app is in front, also on a faster display.
- Draw only the levels and the plots in each frame. Put a part that stays the same between two changes in `still`. Change the numbers of the levels 10 times each second at most, so that the user can read them.
- Suspend visualization work while the window is hidden.

## Design checklist

Review the full window, then each component in each state, at the real window size and then in a 2× screenshot.

- [ ] The window looks like a precise tool, the state of everything is in view, every control is at most one click away, and every part reads as one system with no DAW-style complexity.
- [ ] All values come from the theme module. A new pattern has a name and a reason.
- [ ] The change follows the [UI conventions](#ui-conventions). Edges share axes, and adjacent text shares a baseline.
- [ ] Waveforms, meters, and statuses show the real state of the engine. Nothing shows simulated data.
- [ ] Each exact technical fact is next to the part that it describes, or in its tooltip.
- [ ] Each interactive part shows its [States](#states), and text, spacing, and sizes follow the [Design standards](#design-standards).
- [ ] Contrast meets [Accessibility](#accessibility), and no meaning depends on color alone.
- [ ] The layout holds at the minimum, default, and wide sizes, and at 200% text size of Windows.
- [ ] Every action works from the keyboard with visible focus, each control has a role and a name, and each drag has another control that does the same.
- [ ] Motion is short and functional. Only real meters, waveforms, and spectra move continuously, and they stop while the window is hidden.
- [ ] Each element has a function. No decoration or repeated values.
