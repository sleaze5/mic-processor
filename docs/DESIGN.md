# Design

This file gives the core ideas, the design standards, and the conventions of the UI: visual design, interaction, accessibility, and motion. Write UI text as [WRITING.md](./WRITING.md#ui-text) describes. [ARCHITECTURE.md](./ARCHITECTURE.md#modules) says where UI code goes.

The interface is compact, sharp, technical, dark, quiet, and native, inspired by Zed, LightHost, and Equalizer APO. It uses restrained colors, clear typography, compact spacing, and minimal animation. It never has the complexity of a DAW.

When this file does not cover a case, copy the closest existing pattern in the app. If no pattern fits, follow the description above and the [Design principles](#design-principles), and name the new pattern in the change summary.

## Design principles

Design the interface as one system. Take every value from the theme, and judge every change against the full window. These principles tell you how to apply the rules and how to decide cases that the rules do not cover. If a principle and a rule conflict, obey the rule.

1. Geometric harmony: Derive each inset, border width, and proportion from adjacent elements, and use one radius for everything.
2. Optical precision: Align to perceived edges and visual weight, not to bounding boxes. Center asymmetric glyphs optically. Align adjacent text on one baseline. Balance icon size and stroke against adjacent text.
3. System-wide consistency: Use one spacing scale, type scale, set of color roles, elevation order, radius, and motion set. A one-off value is a defect. Give a role the same appearance and behavior everywhere.
4. Intentional microdetails: Hairlines, separators, icon stroke, focus borders, and interaction states are part of the design. Fix each small inconsistency, because they accumulate.
5. Desktop environmental harmony: Make the interface feel like a native Windows tool, with desktop density, window chrome, and pointer and keyboard conventions. Do not use web page patterns, such as hero sections, oversized cards, gradients, or glass surfaces.
6. Refinement over decoration: Give each element a function. Do not add gradients, glows, blur, decorative illustration, or decorative shadows. Make hierarchy with weight, color step, spacing, and grouping.
7. Interaction craftsmanship: Show clear cause and effect. Give feedback immediately and in proportion to the action.
8. Quality control: Inspect each change at the real window size and in a 2× screenshot, and complete the [Design checklist](#design-checklist).

Each component extends the system. Do not optimize one component at the cost of the full window.

## Theme

- Take every value from `src/ui/theme.rs`: colors, fonts, text sizes, spacing, radii, and borders. Do not write a literal value in a component.
- Name each theme value by its role, such as `text_muted` or `control_border`, never by its look, such as `gray`.
- Add a theme value only when parts share it or a rule needs it. A value that only one module uses is a named constant in that module.
- When a color is near its contrast minimum, a comment on it gives the minimum that it keeps.

## Design standards

These standards give the scales of the theme and the states of every component. The [UI conventions](#ui-conventions) say where to use each one.

### Type

- Titles: the app name, a card, an effect, and a profile use `text_sm`, 0.875 rem, in semibold.
- Content: a control, a label, a description, and a fact use `text_xs`, 0.75 rem. A button, a segment, and a badge use medium weight.
- Plots: a plot label, a meter scale, and an EQ node use `METER_LABEL_SIZE`, 0.75 rem.
- The rem is 16 pixels times the text size of Windows, so every text follows it. No text is smaller than 0.75 rem, which is 12 pixels at 100%.
- Make hierarchy with the size step, the weight, and the color step, not with more sizes.
- Write a group title and a node title of the route in semibold `text_muted`, the node title in capitals.
- Keep the line height at `LINE_HEIGHT`.

### Color roles

- Surfaces: `chrome` for the title bar and the dock, `window_background` for the window, `inset` for plots and the chain, `surface` for panels, `control` for controls, `panel_header` for title strips, and `overlay` for menus and tooltips.
- Interaction: `hover` for a hovered control, `selected` for a pressed or highlighted control, and `accent_fill` for the selected option.
- Text: `text` for content, `text_muted` for secondary text, and `text_faint` for exact technical facts and an inactive label.
- Boundaries: `border` for panels, `border_strong` for menus and tooltips, `control_border` for controls, and `focus_border` for the keyboard focus.
- Status: `accent` for good or active, `warning` for a state to act on, and `danger` for Muted, each with its tint.
- Signal: `waveform_input`, `waveform_output`, and the `meter_` zones, only for signals and level meters.
- Every text color keeps 4.5:1 against each surface that it sits on, also on `hover` and a status tint. Do not put `text_faint` on `selected`, where it falls to 4.3:1.
- `control_border`, `focus_border`, and the meter colors keep 3:1 against their surface.

### Spacing and size

- Space with the rem steps of GPUI: 0.5 for 2 pixels, 1 for 4, 2 for 8, 3 for 12, and 4 for 16. Use 2 between the parts of a group, 3 between groups, and 4 between columns.
- `CONTROL_HEIGHT` is the height of a button, a select, a value field, and an icon button, and keeps them at least 24 by 24 pixels. `SEGMENT_HEIGHT` is the height of a segment, a switch, a toggle button, and a slider, which keep 24 pixels with the gap around them.

### States

Every interactive building block shows each state that applies to it, in the same way everywhere.

- Rest: `control` with `control_border`, `inset` behind segments, or no fill for an icon button and a menu row.
- Hover: the `hover` fill. The track of a switch follows the pointer over its label.
- Pressed: the `selected` fill.
- Keyboard focus: `focus_border` as the border, as [Controls](#controls) says.
- Selected: `accent_fill` with `text`, the accent for an EQ node, or a check in a menu. A selected option does not change on hover.
- On: the accent in the switch track, or in the border and text of a toggle button.
- Disabled: `INACTIVE_OPACITY` and a tooltip that says why. It takes no input.
- Inactive: the label in `text_faint`, while the control keeps its full contrast and stays usable. Its tooltip says when it acts.
- Warning and error: a `notice` with the warning icon and its recovery action, or `toned_text` next to the part.
- Empty: one line that says what is missing and how to add it.

### Responsive layout

- The window is at least 560 by 560 pixels. The content scrolls, and the title bar and the dock stay.
- Parts that share a row stack below their minimum width in the theme: the route nodes below `FLOW_ROW_MIN_WIDTH`, the dock below `DOCK_ROW_MIN_WIDTH`, and groups of parameters below `GROUP_MIN_WIDTH` each.
- Test each change at the minimum size, at the default size, at a wide size, and at 150% and 200% text size of Windows. No text may clip or overlap, and nothing may scroll sideways.
- Truncate a long name in one line instead of wrapping it into a control.

### Navigation and interaction

- Tab and Shift+Tab move through the controls in visual order. The focus shows only after a key press, and the content scrolls to keep it in view.
- An action never depends on hover alone. A tooltip only explains, and the same action has a visible control.
- An icon-only button names its action in its tooltip.
- A pointer gesture has a control that does the same: the EQ nodes have the band tabs and sliders, and a drag reorder has Move up and Move down.
- The tray menu moves with Up and Down and closes with Escape.

## UI conventions

### Shape and space

- Use `RADIUS` for every corner. No other radius exists, and nothing is a pill or a circle.
- Keep controls low and text tight, and give the saved space to the parts around them. Dense never means crowded.
- Separate parts with a border and a gap. Do not use shadows.
- Use the panel for every part: a title strip above its content. A panel without content is only its strip.
- Do not nest panels deeper than chain, effect, and parameter group.

### Color

- Use the accent for the selected option, the active state, and the signal. Do not use it for decoration.
- Use the warning color only for a state that the user should act on or know.
- Use the danger color only for Muted, because Mute silences the output. While muted, show the volume and the mute of each device in Windows without input, because Mute holds them.
- Use `control_border` for the boundary of every control, and `border` for the boundary of a panel.
- Show the input signal in gray and the processed signal in green.
- Use the green, yellow, and red zones only in level meters.

### Type and size

- Use the monospace font for measured or technical values, such as levels, formats, and IDs. Use the UI font for everything else.
- Give sizes that hold text in rems, so that they follow the text size of Windows. Give hairlines, marks, and tracks in pixels.

### Layout

- Put the route at the top, the chain below it, and the signals in the dock. The route card shows the path of the signal as nodes: the input, the process, and the cable. Each node holds the settings of its step, also those in Windows, and arrows join the nodes.
- Parts that share a row stack when one is narrower than its minimum width in the theme.
- The content and the dock use the full width of the window. Groups of parameters take more columns on a wide window.

### Effects

- Give each effect its own panel with a drag strip, its name, its first values, its On switch, Reset when a parameter differs from its default, its order, and Remove. On means that the effect is not bypassed.
- Put the parameters that act on the same thing in one group, with the same group names and order in every effect: Curve or Level, Timing, Detection, Output.
- Show meters and graphs only for an effect that needs them to be adjusted. The preamp shows only its controls.
- Dim a parameter that has no meaning with the current choices. Keep it usable.
- A plugin panel shows the format of the plugin, its full path in a faint line, Open editor when the plugin has an editor, and a slider with the text of the plugin and Reset for each of its first 128 parameters. Its editor shows the rest. A plugin that does not load shows why, with Try again.
- Show every parameter that a built-in effect has. Hide detail behind a choice, such as Custom for the channel mix, only when a preset covers the usual case.

### Controls

- A number has a slider, a value that the user types, and Reset when it differs from its default.
- A choice with up to 4 options is a segmented control. A choice with more options is a select.
- A select opens on Enter, Space, or an arrow. Arrows, Home, and End move in its menu, Enter selects, and Escape closes it. A click on the selected option changes nothing.
- A slider moves by 1% with an arrow, by 10% with Page Up and Page Down, and to its ends with Home and End.
- Show the keyboard focus by the color of the border alone. It never adds an outline or grows the control, and a control without a border shows one inside its bounds. A slider colors its thumb. Show the focus only after the user pressed a key, and scroll the focused control into view.
- Drag shows a preview under the pointer and a line where the part lands. Move up and Move down do the same from the keyboard.
- A notice says what happened, and has a button for its recovery. The user can dismiss the result of an action.

## Native UI

The user must never see UI that looks like a default Windows dialog or control. Everything in the window must look designed as part of the app.

- Draw the title bar in GPUI, with the app name, the status, and the window controls. Hide the title bar of Windows. Mark the drag area and the minimize, maximize, and close buttons as window control areas, so that Windows keeps snap layouts and the resize edges.
- After the window opens, keep every interaction inside the GPUI UI. Do not show Windows message boxes, dialogs, context menus, or tooltips.
- Build every control, such as a button, a select, a slider, or a switch, from the building blocks in `src/ui/`. Do not use native controls.
- Only these native surfaces are allowed: the tray icon with its tooltip and its muted badge, the muted badge on the taskbar button, file dialogs, Windows Sound settings when the app opens them as a fallback, and the editor window of a plugin, whose content the plugin draws.
- The editor window of a plugin opens on the monitor of the window of the app. It passes the scale of its monitor to a VST3 or CLAP editor, and when it moves to a monitor with another scale, it passes the new scale and fits the size of the editor. A VST2 editor reads the scale itself.

## Building blocks

_Editable list: keep its entries current without confirmation, as [AGENTS.md](../AGENTS.md#changing-the-documentation) describes._

- `src/ui/title_bar.rs`: the title bar with the name and version of the app, the status dot, the drag area, the update check, and the window controls. The bar grows with the text size of Windows, so the button of the update check fits.
- `src/ui/update_check.rs`: Check for updates, its status while it checks and after, and Download with the tag of a newer release, which opens its release page.
- `src/ui/controls/`, with one file for each kind of building block: `Panel` with its title strip, as `card` for each part of the route and as `chain_stage` for one step of the chain, `card_header` for the strip, `flow_node` for one node of the route, `group_panel` for related parameters of an effect, `group_grid`, which puts groups side by side when the window is wide enough, `field` for a control with its label above it, `badge` with a tone for a short status, where the danger tone marks Muted, `notice` for a warning inside a card, `button`, `disabled_button` with a tooltip that says why, `icon_button` with a tooltip that names its action, `toggle_button` for a held state such as Freeze, `disabled_toggle_button` with a tooltip that says why, `switch` and its `switch_state`, `segmented`, `select` with toned option descriptions and a menu at least as wide as its trigger and no taller than the window, and for options with groups, a cascading menu with the groups in a narrow menu and the options of the highlighted group in a wider submenu, top-aligned beside it or below it when the window is too narrow, a picker through the detail line of `select`, `slider`, `disabled_slider`, `scroll_indicator`, `toned_text` for a short status in the color of its tone, `plot_label` for a label on a plot, such as the values under the pointer, with a backing that keeps it legible, `text_tooltip`, `tooltip_surface` for the box of every tooltip, and `tooltip_frame`, which gives a tooltip the width at which its text wraps.
- `src/ui/keyboard.rs`: `Control`, the base of every interactive building block, with keyboard focus, the focus border, and the scroll position that keeps the focus visible.
- `src/ui/effect_card.rs`: one effect of the chain, with its header, whose buttons keep their places when one is missing, its description and preset select, meters, the state of a model that loads, fails, or comes late, and parameters, and the Add effect select with a submenu for each category.
- `src/ui/plugin_card.rs`: the content of a plugin panel, with its path, Open editor, the notice when it fails to activate, its parameter sliders with the text of the plugin, and the notice with Try again when it does not load, and Add plugin, which selects the file of a plugin.
- `src/ui/effect_drag.rs`: the grip strip of an effect, the preview while the user drags it, and the line where it lands.
- `src/ui/equalizer_editor.rs`: the response graph of the Parametric EQ with a node for each band, and the controls of the selected band.
- `src/ui/transfer_curve.rs`: the output level for each input level of the compressor and the gate, with a mark at the current input.
- `src/ui/profile_panel.rs`: the profile strip of the chain, with the selection, its actions, and the forms of the actions that need a name, a confirmation, or a file, such as Import and Export.
- `src/ui/tray_menu.rs`: the menu of the tray icon, with Mute in its own section at the top, then processing, monitoring, the profiles, Start with Windows, Open window, and Exit.
- `src/ui/text_field.rs`: a field for one line of text, such as the name of a profile.
- `src/ui/parameter_controls.rs`: the slider with a typed value and Reset, the choice, and the switch of one parameter, the tooltip of its label with its exact behavior, options, range, default, and key, and the status of a parameter that depends on another setting.
- `src/ui/route_notice.rs`: the notices above the cards: why the route does not run, with its recovery action, and the result of the last action.
- `src/ui/icons.rs`: the glyphs of Segoe Fluent Icons, or Segoe MDL2 Assets on Windows 10.
- `src/ui/formats.rs`: the short texts of formats, periods, and durations.
- `src/ui/theme.rs`: the colors, the sizes, which follow the text size of Windows, and the monospace font.
- `src/ui/signal_dock.rs`: the dock at the bottom of the window, with the switch between the waveforms, the spectra, and the spectrogram, the Input switch that shows the mixed input on the waveforms and the spectra, the choice of the signal tap of the spectrogram with its color scale, the axis labels in a gutter left of and below the plot, the In and Out level meters of the signal taps, monitoring, the red Muted badge, the formats of the route, the short-term and momentary loudness of the processed output, the processor usage of the app and the processing load of the audio threads, the latency with its parts and the drift correction in its tooltip, and dropouts with the underruns and overruns in their tooltip.
- `src/ui/plot_axes.rs`: the axis labels of the plots of the dock, the time grid, and the line through the pointer with the values under it.
- `src/ui/playhead.rs`: the smooth scrolling of the waveforms and the spectrogram at the refresh rate of the monitor.
- `src/ui/waveform.rs`: the waveforms of both signal taps over each other for the last 5 seconds, one column per device pixel, on a decibel scale with grid lines for each second and level, and the levels of the time under the pointer.
- `src/ui/spectrum.rs`: the spectra of both signal taps over each other from 20 Hz to 20 kHz, with the held peaks of the processed output, on a logarithmic frequency scale with grid lines, and the levels of the frequency under the pointer.
- `src/ui/spectrogram.rs`: the spectrogram of one signal tap for the last 5 seconds, on a logarithmic frequency scale, in a color ramp from the plot background through the color of the signal tap to the text color, and the level of the frequency and the time under the pointer. It builds an image for each 64 columns once, and only the newest image again.
- `src/ui/frequency_scale.rs`: the logarithmic frequency axis from 20 Hz to 20 kHz of the spectra, the spectrogram, and the response graph of the Parametric EQ, with its grid lines.
- `src/ui/meter.rs`: the level bar with its green, yellow, and red zones, the thinner gray level bar of the mixed input with only its red zone, the RMS and held peak marks, the decibel scale, and the bars of gain reduction, voice probability or SNR with its gray zone below the threshold and its green zone above it, and the gain of the leveler from the middle.
- `src/ui/mute_shortcut.rs`: the recorder of the mute shortcut in the title strip of the route card, with its description in the tooltip, which gives the shortcut to the keyboard hook.
- `src/ui/mute_overlay.rs`: the overlay that shows Muted in red or Unmuted, centered three quarters down the screen, for a moment after each change, above other windows, without the focus, and without taking clicks. A change while it shows hides it briefly first.
- `src/ui/monitoring_panel.rs`: the monitoring section of the dock, with the switch, whose tooltip shows the endpoint ID of the monitor, the monitor device, and the volume.
- `src/ui/route_panel.rs`: the route card with the Fell back to Shared badge, the mute shortcut, Open Sound settings, Mute with the red Muted badge, and the input, process, and cable nodes in one row of equal height with arrows that turn green while the signal flows, or stacked when the window is narrow. The process node holds the block size and the parts of the latency with the drift correction.
- `src/ui/device_panel.rs`: the input node, with the input device, the capture mode, the channel mix, and the input device in Windows, and the cable node, with the output device, the virtual microphone, and the virtual microphone in Windows. The user selects the output device and the virtual microphone apart, and a missing one comes from VB-CABLE. The title strip of each shows the period of its stream with the endpoint ID in the tooltip.
- `src/ui/capture_panel.rs`: the capture mode with its fallback notice for the input node, and the block size for the process node. The channel mix is in `src/ui/channel_mix_panel.rs`.
- `src/ui/microphone_panel.rs`: a microphone in Windows: its volume slider and its mute switch, each with Freeze, both without input while muted, and for the virtual microphone only, its default roles with Set as default microphone.

## Honest UI

- Never show simulated data. Waveforms, meters, and statuses show the real state of the engine.
- Show latency and formats as [AUDIO.md](./AUDIO.md#latency) describes.
- Show an exact technical fact, such as a period, a latency part, a dropout count, or an endpoint ID, in a faint line or a tooltip next to the part that it describes.

## Accessibility

- Give all text a contrast ratio of at least 4.5:1 against its background. A disabled control is the only exception.
- Give meaningful indicators, such as meters, state indicators, focus borders, and control boundaries, a contrast ratio of at least 3:1 against their background.
- Do not dim a control that the user can still use with opacity. Dim only its label, as [States](#states) says.
- Do not rely on color alone. Pair semantic color with text, an icon, or another cue.
- Make every action available from the keyboard. Keep a visible focus indicator, and keep the focus order the same as the visual order.
- Give every drag reorder an accessible alternative: Move up and Move down.
- Keep every target at least 24 by 24 pixels, or that far from the next target.
- Keep text at 0.75 rem or larger, so that it follows the text size of Windows.
- GPUI 0.2.2 gives screen readers no names or roles. Until it does, give each control visible text or a tooltip that names it.

## Motion

- Change states at once, with no transition. A hover, a press, a selection, and a menu that opens are instant, because the user repeats them many times.
- Do not use bounce, spring overshoot, slow fades, or decorative loops.
- The only continuous motion is real meters, waveforms, and spectra. They show the signal, so they keep moving when Windows turns off animation effects.
- If a transition becomes necessary, keep it under 200 ms with an ease-out, take its duration from the theme, and skip it when Windows turns off animation effects.
- Suspend visualization work while the window is hidden.

## Design checklist

Review the full window, then each component in each state, at the real window size and then in a 2× screenshot.

- [ ] Each screen is compact, dark, quiet, and native, and reads as one system with no DAW-style complexity.
- [ ] All values come from the theme module. A new pattern has a name and a reason.
- [ ] The change follows the [UI conventions](#ui-conventions). Edges share axes, and adjacent text shares a baseline.
- [ ] Waveforms, meters, and statuses show the real state of the engine. Nothing shows simulated data.
- [ ] Each exact technical fact is in a faint line or a tooltip next to the part that it describes.
- [ ] Each interactive part shows its [States](#states), and text, spacing, and sizes follow the [Design standards](#design-standards).
- [ ] Contrast meets [Accessibility](#accessibility), and no meaning depends on color alone.
- [ ] The layout holds at the minimum, default, and wide sizes, and at 200% text size of Windows.
- [ ] Every action works from the keyboard with visible focus, and each drag reorder has Move up and Move down.
- [ ] Motion is short and functional. Only real meters, waveforms, and spectra move continuously, and they stop while the window is hidden.
- [ ] Each element has a function. No decoration or repeated values.
