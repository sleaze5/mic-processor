use gpui::{Pixels, Rems, Rgba, px, rgb, rgba};

pub const TITLE_BAR_HEIGHT: Pixels = px(32.0);
pub const TITLE_BAR_CONTROL_INSET: Pixels = px(4.0);
pub const CAPTION_BUTTON_WIDTH: Pixels = px(46.0);
pub const CAPTION_GLYPH_SIZE: Pixels = px(10.0);
pub const BASE_TEXT_SIZE: f32 = 16.0;
pub const RADIUS: Pixels = px(2.0);
pub const LINE_WIDTH: Pixels = px(1.0);
pub const CURVE_WIDTH: Pixels = px(2.0);
// The distance between the points of a plotted curve.
pub const CURVE_STEP: Pixels = px(2.0);
pub const LINE_HEIGHT: f32 = 1.35;
pub const CONTROL_HEIGHT: Rems = Rems(1.5);
pub const SEGMENT_HEIGHT: Rems = Rems(1.375);
pub const PANEL_PADDING: Pixels = px(12.0);
pub const CONTENT_PADDING: Rems = Rems(0.75);
pub const PANEL_HEADER_HEIGHT: Rems = Rems(2.125);
pub const PICKER_HEIGHT: Rems = Rems(2.625);
pub const PICKER_MIN_WIDTH: Rems = Rems(16.5);
pub const MENU_MARGIN: Pixels = px(8.0);
pub const MENU_MIN_WIDTH: Rems = Rems(17.5);
pub const MENU_MAX_WIDTH: Rems = Rems(30.0);
pub const MENU_MAX_HEIGHT: Rems = Rems(21.25);
pub const TOOLTIP_MAX_WIDTH: Rems = Rems(24.0);
pub const SIGNAL_PLOT_HEIGHT: Rems = Rems(8.0);
pub const MONITORING_WIDTH: Rems = Rems(19.0);
pub const DOCK_ROW_MIN_WIDTH: Rems = Rems(48.0);
pub const DRAG_STRIP_WIDTH: Pixels = px(20.0);
pub const GRIP_DOT_SIZE: Pixels = px(2.0);
pub const GRIP_GAP: Pixels = px(3.0);
pub const DROP_LINE_OFFSET: Pixels = px(5.0);
pub const DROP_LINE_WIDTH: Pixels = px(2.0);
pub const TRANSFER_CURVE_SIZE: Rems = Rems(8.0);
pub const CURVE_MARK_SIZE: Pixels = px(6.0);
pub const EQUALIZER_HEIGHT: Rems = Rems(15.0);
pub const TRAY_MENU_WIDTH: Rems = Rems(15.0);
pub const TRAY_MENU_PADDING: Pixels = px(4.0);
pub const MUTE_OVERLAY_WIDTH: Rems = Rems(7.25);
pub const MUTE_OVERLAY_HEIGHT: Rems = Rems(2.25);
pub const MUTE_OVERLAY_ICON_SIZE: Rems = Rems(1.25);
pub const MENU_ROW_HEIGHT: Rems = Rems(1.75);
pub const PROFILE_WIDTH: Rems = Rems(14.0);
pub const PRESET_WIDTH: Rems = Rems(11.0);
pub const FILTER_TYPE_WIDTH: Rems = Rems(9.0);
pub const EQUALIZER_NODE_SIZE: Pixels = px(20.0);
pub const METER_TEXT_WIDTH: Rems = Rems(3.5);
pub const METER_NAME_WIDTH: Rems = Rems(2.5);
pub const PARAMETER_LABEL_WIDTH: Rems = Rems(7.25);
pub const GROUP_MIN_WIDTH: Rems = Rems(21.0);
// Fits the input, process, and cable nodes of the route in one row.
pub const FLOW_ROW_MIN_WIDTH: Rems = Rems(54.0);
pub const PROCESS_NODE_WIDTH: Rems = Rems(14.0);
pub const FLOW_CONNECTOR_SIZE: Rems = Rems(1.25);
pub const WINDOWS_LABEL_WIDTH: Rems = Rems(3.5);
pub const SHORTCUT_WIDTH: Rems = Rems(8.0);
pub const GROUP_HEADER_HEIGHT: Rems = Rems(1.625);
pub const INACTIVE_OPACITY: f32 = 0.4;
pub const VALUE_FIELD_WIDTH: Rems = Rems(5.75);
pub const WEIGHT_WIDTH: Rems = Rems(2.125);
pub const PERCENTAGE_WIDTH: Rems = Rems(3.625);
// Fits "-60 dB" in the monospace font at the extra small size.
pub const MONITOR_VOLUME_WIDTH: Rems = Rems(3.0);
pub const ICON_SIZE: Rems = Rems(0.875);
pub const STATUS_DOT_SIZE: Pixels = px(6.0);
pub const METER_HEIGHT: Pixels = px(7.0);
pub const METER_MARK_WIDTH: Pixels = px(2.0);
pub const METER_GAP: Pixels = px(2.0);
pub const METER_TICK_HEIGHT: Pixels = px(3.0);
pub const METER_SCALE_HEIGHT: Rems = Rems(1.0);
pub const METER_LABEL_WIDTH: Rems = Rems(2.0);
// The smallest text, which matches the extra small size.
pub const METER_LABEL_SIZE: Rems = Rems(0.75);
pub const LEGEND_SIZE: Pixels = px(8.0);
pub const BADGE_PADDING_Y: Pixels = px(2.0);
pub const SLIDER_TRACK_HEIGHT: Pixels = px(3.0);
pub const SLIDER_THUMB_WIDTH: Pixels = px(6.0);
pub const SLIDER_THUMB_HEIGHT: Pixels = px(14.0);
pub const SCROLL_INDICATOR_WIDTH: Pixels = px(4.0);
pub const SWITCH_WIDTH: Pixels = px(28.0);
pub const SWITCH_HEIGHT: Pixels = px(14.0);
pub const SWITCH_PADDING: Pixels = px(2.0);
pub const SWITCH_THUMB_WIDTH: Pixels = px(10.0);
pub const SWITCH_THUMB_HEIGHT: Pixels = px(8.0);
// Every Windows version has Consolas.
pub const MONOSPACE_FONT: &str = "Consolas";

pub fn window_background() -> Rgba {
	rgb(0x0f_10_12)
}

/// Keeps the labels of a plot legible above its waveforms and spectra.
pub fn plot_label_background() -> Rgba {
	rgba(0x0f_10_12_b8)
}

pub fn chrome() -> Rgba {
	rgb(0x0b_0c_0e)
}

pub fn surface() -> Rgba {
	rgb(0x16_17_1a)
}

pub fn panel_header() -> Rgba {
	rgb(0x1d_1f_24)
}

pub fn inset() -> Rgba {
	rgb(0x12_13_17)
}

pub fn overlay() -> Rgba {
	rgb(0x1c_1e_22)
}

pub fn control() -> Rgba {
	rgb(0x1a_1c_20)
}

pub fn hover() -> Rgba {
	rgb(0x24_26_2b)
}

pub fn selected() -> Rgba {
	rgb(0x2a_2d_33)
}

pub fn border() -> Rgba {
	rgb(0x2a_2d_33)
}

pub fn border_strong() -> Rgba {
	rgb(0x3a_3e_45)
}

// Has a contrast of 3:1 on every background.
pub fn control_border() -> Rgba {
	rgb(0x6a_70_7a)
}

pub fn focus_border() -> Rgba {
	rgb(0xb8_e0_c6)
}

pub fn text() -> Rgba {
	rgb(0xe6_e8_eb)
}

pub fn text_muted() -> Rgba {
	rgb(0x9a_a0_a8)
}

// Has a contrast of 4.5:1 on every background but `selected`.
pub fn text_faint() -> Rgba {
	rgb(0x8a_90_99)
}

pub fn accent() -> Rgba {
	rgb(0x6c_b4_8a)
}

pub fn accent_fill() -> Rgba {
	rgb(0x2f_55_40)
}

pub fn accent_tint() -> Rgba {
	rgba(0x6c_b4_8a_24)
}

pub fn meter_safe() -> Rgba {
	rgb(0x4c_c9_6a)
}

pub fn meter_safe_dim() -> Rgba {
	rgb(0x1c_4a_2a)
}

pub fn meter_warning() -> Rgba {
	rgb(0xe0_b0_4a)
}

pub fn meter_warning_dim() -> Rgba {
	rgb(0x57_43_1a)
}

pub fn meter_clip() -> Rgba {
	rgb(0xe0_5d_5d)
}

pub fn meter_danger_dim() -> Rgba {
	rgb(0x5c_20_24)
}

pub fn waveform_input() -> Rgba {
	rgb(0x7e_85_8e)
}

pub fn waveform_output() -> Rgba {
	rgba(0x5c_d0_8a_c8)
}

pub fn warning() -> Rgba {
	rgb(0xe0_a4_5d)
}

// Has a contrast of 4.5:1 on its tint over every background.
pub fn danger() -> Rgba {
	rgb(0xee_72_72)
}

pub fn danger_tint() -> Rgba {
	rgba(0xee_72_72_24)
}

pub fn warning_tint() -> Rgba {
	rgba(0xe0_a4_5d_1f)
}

pub fn close_hover() -> Rgba {
	rgb(0xc4_2b_1c)
}
