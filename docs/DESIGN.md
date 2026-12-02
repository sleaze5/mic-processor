# Design

This file gives the core ideas of the UI: visual design, interaction, accessibility, and motion. The visual design comes later, so this file gives only principles and rules. The details come with the UI. Write UI text as [WRITING.md](./WRITING.md#ui-text) describes. [ARCHITECTURE.md](./ARCHITECTURE.md#modules) says where UI code goes.

The interface is compact, modern, dark, quiet, and native, inspired by Zed, LightHost, and Equalizer APO. It uses restrained colors, clear typography, compact spacing, and minimal animation. It never has the complexity of a DAW.

When this file does not cover a case, copy the closest existing pattern in the app. If no pattern fits, follow the description above and the [Design principles](#design-principles), and name the new pattern in the change summary.

## Design principles

Design the interface as one system. Take every value from the theme, and judge every change against the full window. These principles tell you how to apply the rules and how to decide cases that the rules do not cover. If a principle and a rule conflict, obey the rule.

1. Geometric harmony: Derive each radius, inset, border width, and proportion from adjacent elements. Keep nested corners concentric: inner radius = outer radius − padding − border width. Use one radius for each component family.
2. Optical precision: Align to perceived edges and visual weight, not to bounding boxes. Center asymmetric glyphs optically. Align adjacent text on one baseline. Balance icon size and stroke against adjacent text.
3. System-wide consistency: Use one spacing scale, type scale, set of color roles, elevation order, radius scale, and motion set. A one-off value is a defect. Give a role the same appearance and behavior everywhere.
4. Intentional microdetails: Hairlines, separators, icon stroke, focus rings, and interaction states are part of the design. Fix each small inconsistency, because they accumulate.
5. Desktop environmental harmony: Make the interface feel like a native Windows tool, with desktop density, window chrome, and pointer and keyboard conventions. Do not use web page patterns, such as hero sections, oversized cards, gradients, or glass surfaces.
6. Refinement over decoration: Give each element a function. Do not add gradients, glows, blur, decorative illustration, or decorative shadows. Make hierarchy with weight, color step, spacing, and grouping.
7. Interaction craftsmanship: Show clear cause and effect. Give feedback immediately and in proportion to the action.
8. Quality control: Inspect each change at the real window size and in a 2× screenshot, and complete the [Design checklist](#design-checklist).

Each component extends the system. Do not optimize one component at the cost of the full window.

## Theme

- Take every value from one theme module in `src/ui/`, once it exists: colors, fonts, text sizes, spacing, radii, borders, and durations. Do not write a literal value in a component.
- Name each theme value by its role.

## Native UI

The user must never see UI that looks like a default Windows dialog or control. Everything in the window must look designed as part of the app.

- Draw the title bar in GPUI, with the app name, the status, and the window controls. Hide the title bar of Windows. Mark the drag area and the minimize, maximize, and close buttons as window control areas, so that Windows keeps snap layouts and the resize edges.
- After the window opens, keep every interaction inside the GPUI UI. Do not show Windows message boxes, dialogs, context menus, or tooltips.
- Build every control, such as a button, a select, a slider, or a switch, from the building blocks in `src/ui/`. Do not use native controls.
- Only these native surfaces are allowed: the tray icon and its menu, file dialogs, and Windows Sound settings when the app opens them as a fallback.

## Building blocks

_Editable list: keep its entries current without confirmation, as [AGENTS.md](../AGENTS.md#changing-the-documentation) describes._

- `src/ui/title_bar.rs`: the title bar with the status dot, the drag area, and the window controls.
- `src/ui/controls.rs`: `Panel` with its title strip, as `card` for each part of the route and as `chain_stage` for one step of the chain, `card_header` for the strip, `group_panel` for related parameters of an effect, `field` for a control with its label above it, `badge` with a tone for a short status, `notice` for a warning inside a card, `fact` for a monospace value in Diagnostics, `button`, `icon_button` with a tooltip that names its action, `switch`, `segmented`, `select`, a picker through the detail line of `select`, `slider`, `scroll_indicator`, and `text_tooltip`.
- `src/ui/keyboard.rs`: `Control`, the base of every interactive building block, with keyboard focus, the focus ring, and the scroll position that keeps the focus visible.
- `src/ui/effect_card.rs`: one effect of the chain, with its header, meters, and parameters.
- `src/ui/effect_drag.rs`: the grip strip of an effect, the preview while the user drags it, and the line where it lands.
- `src/ui/equalizer_editor.rs`: the response graph of the Parametric EQ with a node for each band, and the controls of the selected band.
- `src/ui/transfer_curve.rs`: the output level for each input level of the compressor and the gate, with a mark at the current input.
- `src/ui/parameter_controls.rs`: the slider with a typed value and Reset, the choice, and the switch of one parameter.
- `src/ui/route_notice.rs`: the notices above the cards: why the route does not run, with its recovery action, and the result of the last action.
- `src/ui/icons.rs`: the glyphs of Segoe Fluent Icons, or Segoe MDL2 Assets on Windows 10.
- `src/ui/formats.rs`: the short texts of formats, periods, and durations.
- `src/ui/theme.rs`: the colors, the sizes, which follow the text size of Windows, the content width, and the monospace font.
- `src/ui/signal_dock.rs`: the dock at the bottom of the window, with the waveforms and the level meters of the signal taps, monitoring, the formats of the route, the latency, and dropouts.
- `src/ui/waveform.rs`: the scrolling waveforms of both signal taps over each other, on a decibel scale with labeled grid lines.
- `src/ui/meter.rs`: the level bar with its green, yellow, and red zones, the RMS and held peak marks, and the decibel scale.
- `src/ui/monitoring_panel.rs`: the monitoring section of the dock.
- `src/ui/diagnostics_panel.rs`: the collapsed card with exact formats, periods, the latency parts, the drift correction, dropouts, and endpoint IDs.

## Honest UI

- Never show simulated data. Waveforms, meters, and statuses show the real state of the engine.
- Show latency and formats as [AUDIO.md](./AUDIO.md#latency) describes.
- Keep advanced diagnostics compact and separate from normal operation.

## Accessibility

- Give all text a contrast ratio of at least 4.5:1 against its background.
- Give meaningful indicators, such as meters, state indicators, focus rings, and control boundaries, a contrast ratio of at least 3:1 against their background.
- Do not rely on color alone. Pair semantic color with text, an icon, or another cue.
- Make every action available from the keyboard. Keep a visible focus indicator, and keep the focus order the same as the visual order.
- Give every drag reorder an accessible alternative: Move up and Move down.

## Motion

- Keep motion short and functional. If the user waits for an animation, it is too slow.
- Do not use bounce, spring overshoot, slow fades, or decorative loops.
- The only continuous motion is real meters and waveforms.
- Suspend visualization work while the window is hidden.

## Design checklist

Review the full window, then each component in each state, at the real window size and then in a 2× screenshot.

- [ ] Each screen is compact, dark, quiet, and native, and reads as one system with no DAW-style complexity.
- [ ] All values come from the theme module. A new pattern has a name and a reason.
- [ ] Each radius matches its role, and nested corners are concentric. Edges share axes, and adjacent text shares a baseline.
- [ ] Waveforms, meters, and statuses show the real state of the engine. Nothing shows simulated data.
- [ ] Advanced diagnostics are compact and separate from normal operation.
- [ ] Contrast meets [Accessibility](#accessibility), and no meaning depends on color alone.
- [ ] Every action works from the keyboard with visible focus, and each drag reorder has Move up and Move down.
- [ ] Motion is short and functional. Only real meters and waveforms move continuously, and they stop while the window is hidden.
- [ ] Each element has a function. No decoration or repeated values.
