use gpui::{DefiniteLength, FontWeight, Pixels, Rems, Rgba, px, rgb, rgba};

/// The text size of Windows changes the rem, and every length in rems follows it.
pub const BASE_TEXT_SIZE: f32 = 16.0;

/// A length in pixels at a text size and a scaling of 100%.
const fn at_full_size(length: f32) -> Rems {
	Rems(length / BASE_TEXT_SIZE)
}

pub const FONT: &str = "Geist";
pub const WEIGHT_TEXT: FontWeight = FontWeight::NORMAL;
pub const WEIGHT_STRONG: FontWeight = FontWeight::MEDIUM;
pub const TEXT_SMALL: Rems = at_full_size(12.0);
pub const TEXT_BODY: Rems = at_full_size(13.0);
/// The numbers at the axes of a plot.
pub const TEXT_AXIS: Rems = at_full_size(11.0);
pub const LINE_HEIGHT: f32 = 1.35;

pub const RADIUS: Rems = at_full_size(3.0);
pub const RADIUS_SMALL: Rems = at_full_size(2.0);
pub const RADIUS_MENU: Rems = at_full_size(5.0);
pub const LINE_WIDTH: Pixels = px(1.0);

pub const TITLE_BAR_HEIGHT: Rems = at_full_size(38.0);
pub const CAPTION_BUTTON_WIDTH: Rems = at_full_size(46.0);
pub const PROFILE_BAR_HEIGHT: Rems = at_full_size(38.0);
pub const PROFILE_TABS_MAX_HEIGHT: Rems = at_full_size(114.0);
/// In a narrower bar, the actions go below the tabs.
pub const PROFILE_TABS_MIN_WIDTH: Rems = at_full_size(320.0);
pub const PROFILE_TAB_MAX_WIDTH: Rems = at_full_size(200.0);
pub const PROFILE_NAME_WIDTH: Rems = at_full_size(220.0);
pub const STATUS_BAR_HEIGHT: Rems = at_full_size(30.0);
pub const STATUS_GAP: Rems = at_full_size(18.0);
pub const STATUS_MARK_SIZE: Rems = at_full_size(8.0);

pub const PANE_WIDTH: Rems = at_full_size(296.0);
pub const PANE_PADDING: Rems = at_full_size(14.0);
/// The panes and a useful chain fit side by side.
pub const THREE_COLUMNS_MIN_WIDTH: Rems = at_full_size(1200.0);
pub const TWO_COLUMNS_MIN_WIDTH: Rems = at_full_size(840.0);
/// The signals keep their place above the effects.
pub const FIXED_SIGNALS_MIN_HEIGHT: Rems = at_full_size(640.0);
/// In a lower window, the bars scroll with the content.
pub const FIXED_BARS_MIN_HEIGHT: Rems = at_full_size(480.0);
pub const HELP_AREA_HEIGHT: Rems = at_full_size(166.0);
pub const HELP_STRIP_HEIGHT: Rems = at_full_size(78.0);

pub const SECTION_TOP_PADDING: Rems = at_full_size(12.0);
pub const SECTION_BOTTOM_PADDING: Rems = at_full_size(18.0);
pub const PANE_ROW_GAP: Rems = at_full_size(8.0);
pub const PANE_ROW_INNER_GAP: Rems = at_full_size(6.0);
pub const ROW_GAP: Rems = at_full_size(5.0);
pub const CONTROL_HEIGHT: Rems = at_full_size(26.0);
pub const FACT_HEIGHT: Rems = at_full_size(21.0);
pub const ICON_SIZE: Rems = at_full_size(16.0);
pub const SMALL_ICON_SIZE: Rems = at_full_size(14.0);
/// The space around the icon of an icon button, which is as high as a control.
pub const ICON_BUTTON_INSET: Rems = at_full_size(5.0);

pub const SWITCH_WIDTH: Rems = at_full_size(26.0);
pub const SWITCH_HEIGHT: Rems = at_full_size(14.0);
pub const SWITCH_BLOCK_WIDTH: Rems = at_full_size(10.0);
pub const SWITCH_INSET: Rems = at_full_size(2.0);

/// The space between a number and its unit.
pub const UNIT_GAP: Pixels = px(4.0);
pub const RESET_SIZE: Rems = at_full_size(20.0);
pub const FIELD_TRACK_HEIGHT: Pixels = px(3.0);
pub const FIELD_HANDLE_HEIGHT: Pixels = px(7.0);
pub const FIELD_HANDLE_WIDTH: Pixels = px(2.0);
pub const CARET_WIDTH: Pixels = px(1.0);
pub const SELECTION_BAR_WIDTH: Pixels = px(2.0);
pub const FOCUS_RING_WIDTH: Pixels = px(2.0);
pub const INACTIVE_OPACITY: f32 = 0.4;

/// The values of an effect that is off, which the user can still change. It keeps
/// `text_low` at a contrast of 4.5:1 on a field.
pub const BYPASSED_OPACITY: f32 = 0.86;

pub const MENU_MARGIN: Pixels = px(8.0);
pub const MENU_MIN_WIDTH: Rems = at_full_size(180.0);
pub const MENU_MAX_WIDTH: Rems = at_full_size(600.0);
pub const MENU_MAX_HEIGHT: Rems = at_full_size(560.0);
pub const MENU_ROW_HEIGHT: Rems = at_full_size(30.0);
pub const SCROLL_INDICATOR_WIDTH: Pixels = px(4.0);

pub const SIGNAL_HEIGHT: Rems = at_full_size(158.0);
pub const LEVEL_METER_WIDTH: Rems = at_full_size(44.0);
pub const LEVEL_BAR_WIDTH: Rems = at_full_size(16.0);
pub const PLOT_LABEL_WIDTH: Rems = at_full_size(48.0);
pub const PLOT_GUTTER_WIDTH: Rems = at_full_size(30.0);
pub const LEGEND_HEIGHT: Rems = at_full_size(8.0);
pub const LEGEND_WIDTH: Rems = at_full_size(64.0);
pub const CURVE_WIDTH: Pixels = px(2.0);
/// The distance between the points of a plotted curve.
pub const CURVE_STEP: Pixels = px(2.0);
pub const CURVE_MARK_SIZE: Pixels = px(8.0);

pub const LATENCY_BAR_HEIGHT: Rems = at_full_size(8.0);
pub const BAR_HEIGHT: Pixels = px(4.0);
pub const BAR_MARK_WIDTH: Pixels = px(2.0);
pub const DROP_LINE_WIDTH: Pixels = px(2.0);

pub const EFFECT_HEADER_HEIGHT: Rems = at_full_size(40.0);
/// The level of every effect is at the same place, and so is its switch.
pub const EFFECT_LEVEL_WIDTH: Rems = at_full_size(140.0);
pub const EFFECT_NARROW_LEVEL_WIDTH: Rems = at_full_size(72.0);
/// The row of an effect has space for the wide level bar.
pub const EFFECT_WIDE_ROW_MIN_WIDTH: Rems = at_full_size(640.0);
pub const EFFECT_TITLE_MIN_WIDTH: Rems = at_full_size(250.0);
/// The switch and the menu of the actions.
pub const EFFECT_ACTIONS_WIDTH: Rems = at_full_size(64.0);
pub const PRESET_WIDTH: Rems = at_full_size(136.0);
pub const EFFECT_GRAPH_SIZE: Rems = at_full_size(168.0);
pub const EFFECT_CURVE_HEIGHT: Rems = at_full_size(136.0);
pub const EFFECT_GAP: Rems = at_full_size(20.0);
pub const EFFECT_COLUMN_MIN_WIDTH: Rems = at_full_size(256.0);
pub const PARAMETER_LABEL_WIDTH: Rems = at_full_size(146.0);
pub const METER_NAME_WIDTH: Rems = at_full_size(64.0);
pub const METER_TEXT_WIDTH: Rems = at_full_size(58.0);

/// Two of these fit in a row with a gap between them.
pub const HALF_ROW: DefiniteLength = DefiniteLength::Fraction(0.485);

pub const EQUALIZER_HEIGHT: Rems = at_full_size(184.0);
pub const EQUALIZER_NODE_SIZE: Rems = at_full_size(18.0);
/// Every value of a band fits in one row.
pub const EQUALIZER_ROW_MIN_WIDTH: Rems = at_full_size(742.0);
pub const BAND_GAP: Rems = at_full_size(6.0);
pub const BAND_NUMBER_WIDTH: Rems = at_full_size(16.0);
pub const BAND_SWITCH_WIDTH: Rems = at_full_size(26.0);
/// Seven icons in one frame.
pub const BAND_TYPES_WIDTH: Rems = at_full_size(184.0);
pub const BAND_FREQUENCY_WIDTH: Rems = at_full_size(84.0);
pub const BAND_GAIN_WIDTH: Rems = at_full_size(72.0);
pub const BAND_UNIT_WIDTH: Rems = at_full_size(98.0);
pub const BAND_WIDTH_WIDTH: Rems = at_full_size(64.0);
pub const BAND_SLOPE_WIDTH: Rems = at_full_size(124.0);
pub const OUTPUT_GAIN_WIDTH: Rems = at_full_size(300.0);

pub fn window_background() -> Rgba {
	rgb(0x0a_0a_0a)
}

/// The line between two parts of the window.
pub fn separator() -> Rgba {
	rgb(0x1f_1f_1f)
}

/// A row or a button under the pointer.
pub fn row_hover() -> Rgba {
	rgb(0x14_14_14)
}

pub fn row_selected() -> Rgba {
	rgb(0x1b_1b_1b)
}

pub fn row_pressed() -> Rgba {
	rgb(0x26_26_26)
}

pub fn field() -> Rgba {
	rgb(0x14_14_14)
}

/// The field whose value the user changes.
pub fn field_changing() -> Rgba {
	rgb(0x0f_1f_17)
}

pub fn field_border() -> Rgba {
	rgb(0x2a_2a_2a)
}

pub fn field_border_hover() -> Rgba {
	rgb(0x4a_4a_4a)
}

pub fn field_track() -> Rgba {
	rgb(0x26_26_26)
}

/// The part of the track up to the value.
pub fn field_fill() -> Rgba {
	rgb(0x8b_8b_8b)
}

pub fn option_selected() -> Rgba {
	rgb(0x29_29_29)
}

pub fn option_selected_border() -> Rgba {
	rgb(0x60_60_60)
}

/// Has a contrast of 3:1 on the window.
pub fn switch_off_border() -> Rgba {
	rgb(0x60_60_60)
}

pub fn switch_off_block() -> Rgba {
	rgb(0x75_75_75)
}

/// The surface of a menu and a tooltip, over the other parts.
pub fn menu_background() -> Rgba {
	rgb(0x0e_0e_0e)
}

pub fn menu_border() -> Rgba {
	rgb(0x2f_2f_2f)
}

pub fn text() -> Rgba {
	rgb(0xff_ff_ff)
}

/// A label, an icon, and an option that is not selected.
pub fn text_muted() -> Rgba {
	rgb(0xa6_a6_a6)
}

/// A unit and a detail. Has a contrast of 4.5:1 on a selected option.
pub fn text_low() -> Rgba {
	rgb(0x90_90_90)
}

pub fn accent() -> Rgba {
	rgb(0x3e_cf_7c)
}

/// Selected text, and the middle of the ramp of the output spectrogram.
pub fn accent_surface() -> Rgba {
	rgb(0x12_3d_26)
}

pub fn text_on_accent() -> Rgba {
	rgb(0x00_00_00)
}

/// A state that the user should know or act on.
pub fn warning() -> Rgba {
	rgb(0xe8_b1_3a)
}

/// Mute and clipping only.
pub fn danger() -> Rgba {
	rgb(0xff_5c_5c)
}

/// The close button of the window under the pointer.
pub fn close_hover() -> Rgba {
	rgb(0xb3_26_1e)
}

pub fn plot_background() -> Rgba {
	rgb(0x10_10_10)
}

pub fn plot_line() -> Rgba {
	rgb(0x1d_1d_1d)
}

/// The zero line of a plot, and the line through a point that matters.
pub fn plot_line_strong() -> Rgba {
	rgb(0x3a_3a_3a)
}

/// Fills the response of the selected band of the equalizer.
pub fn selected_band_area() -> Rgba {
	rgba(0x3e_cf_7c_38)
}

/// The lines through the pointer on a plot.
pub fn plot_pointer() -> Rgba {
	rgb(0x75_75_75)
}

/// Keeps the labels of a plot legible above its waveforms and spectra.
pub fn plot_label_background() -> Rgba {
	rgba(0x10_10_10_c8)
}

/// The input signal in every plot and meter.
pub fn input_signal() -> Rgba {
	rgb(0x9a_9a_9a)
}

pub fn input_signal_dim() -> Rgba {
	rgb(0x5c_5c_5c)
}

/// Its transparency keeps the input signal visible behind it.
pub fn output_signal() -> Rgba {
	rgba(0x3e_cf_7c_d8)
}

pub fn output_signal_dim() -> Rgba {
	rgb(0x1f_70_44)
}

/// The colors of the parts of the latency, from the first to the last.
pub fn latency_parts() -> [Rgba; 5] {
	[0xff_ff_ff, 0xc4_c4_c4, 0x9a_9a_9a, 0x75_75_75, 0x56_56_56].map(rgb)
}

pub mod tray_menu {
	use gpui::{Pixels, Rems, px};

	use super::at_full_size;

	pub const WIDTH: Rems = at_full_size(276.0);
	pub const BORDER_WIDTH: Pixels = px(1.0);
	/// The space above and below a group of rows.
	pub const PADDING: Rems = at_full_size(5.0);
	pub const LEVEL_HEIGHT: Rems = at_full_size(20.0);
	pub const LEVEL_NAME_WIDTH: Rems = at_full_size(24.0);
	pub const LEVEL_TEXT_WIDTH: Rems = at_full_size(36.0);
	/// The label above a group of rows.
	pub const LABEL_HEIGHT: Rems = at_full_size(26.0);
	pub const ROW_HEIGHT: Rems = at_full_size(32.0);
	pub const ROW_PADDING: Rems = at_full_size(14.0);
}

pub mod mute_overlay {
	use gpui::Rems;

	use super::at_full_size;

	pub const WIDTH: Rems = at_full_size(124.0);
	pub const HEIGHT: Rems = at_full_size(40.0);
	pub const ICON_SIZE: Rems = at_full_size(18.0);
}
