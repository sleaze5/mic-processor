//! The colors and sizes of the UI.

use gpui::{Pixels, Rgba, px, rgb, rgba};

pub const TITLE_BAR_HEIGHT: Pixels = px(36.0);
pub const CAPTION_BUTTON_WIDTH: Pixels = px(46.0);
pub const CONTROL_HEIGHT: Pixels = px(28.0);
pub const PICKER_HEIGHT: Pixels = px(44.0);
/// The content stays readable on wide windows instead of stretching.
pub const CONTENT_MAX_WIDTH: Pixels = px(1040.0);
/// Two cards share a row when each can be at least this wide.
pub const COLUMN_MIN_WIDTH: Pixels = px(400.0);
pub const ICON_SIZE: Pixels = px(14.0);
/// Technical values, such as formats and endpoint IDs, use a monospace font
/// that every Windows version has.
pub const MONOSPACE_FONT: &str = "Consolas";

pub fn window_background() -> Rgba {
	rgb(0x0f_10_12)
}

pub fn chrome() -> Rgba {
	rgb(0x0b_0c_0e)
}

pub fn surface() -> Rgba {
	rgb(0x16_17_1a)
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

pub fn text() -> Rgba {
	rgb(0xe6_e8_eb)
}

pub fn text_muted() -> Rgba {
	rgb(0x9a_a0_a8)
}

pub fn text_faint() -> Rgba {
	rgb(0x6e_74_7c)
}

pub fn accent() -> Rgba {
	rgb(0x6c_b4_8a)
}

pub fn accent_tint() -> Rgba {
	rgba(0x6c_b4_8a_24)
}

pub fn primary_button() -> Rgba {
	rgb(0x2b_4a_39)
}

pub fn primary_button_hover() -> Rgba {
	rgb(0x34_5a_45)
}

pub fn meter_peak() -> Rgba {
	rgb(0x2f_5a_43)
}

pub fn meter_track() -> Rgba {
	rgb(0x22_24_28)
}

pub fn meter_clip() -> Rgba {
	rgb(0xe0_5d_5d)
}

pub fn warning() -> Rgba {
	rgb(0xe0_a4_5d)
}

pub fn warning_tint() -> Rgba {
	rgba(0xe0_a4_5d_1f)
}

pub fn close_hover() -> Rgba {
	rgb(0xc4_2b_1c)
}
