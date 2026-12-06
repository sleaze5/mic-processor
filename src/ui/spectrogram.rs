use std::collections::VecDeque;
use std::sync::Arc;

use gpui::{
	Bounds, ContentMask, Corners, Div, Pixels, Rems, RenderImage, Rgba, Window, canvas,
	div, fill, point, prelude::*, size,
};
use image::{Frame, RgbaImage};
use mic_processor::dsp::LOWEST_AUDIBLE_HERTZ;
use mic_processor::engine::{PROCESSING_SAMPLE_RATE, SPECTRUM_HOP_SAMPLES, Spectrum};
use mic_processor::settings::SignalTap;

use super::frequency_scale::{frequency_at, frequency_fraction};
use super::playhead::Playhead;
use super::plot_axes::{
	AxisLabel, PlotPointer, axis_text, frequency_text, seconds_ago_text, time_labels,
};
use super::spectrum::{level_between, level_text};
use super::theme;
use super::waveform::WINDOW_SECONDS;

const COLUMNS_PER_SECOND: f64 =
	PROCESSING_SAMPLE_RATE as f64 / SPECTRUM_HOP_SAMPLES as f64;
const WINDOW_COLUMNS: f64 = WINDOW_SECONDS * COLUMNS_PER_SECOND;
// One extra second covers the lag of the playhead.
#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "6 seconds of columns is a small positive count."
)]
const CAPACITY_COLUMNS: usize = (WINDOW_COLUMNS + COLUMNS_PER_SECOND) as usize;
// More rows than the plot has pixels at 100% text size. The GPU scales them smoothly.
const ROW_COUNT: usize = 256;
const TILE_COLUMNS: u64 = 64;
// The smooth scaling of the GPU blends in the pixels around an image, so each tile
// repeats the edges of its neighbors outside the part that it shows.
const TILE_MARGIN: usize = 1;
const TILE_WIDTH: u64 = TILE_COLUMNS + 2 * TILE_MARGIN as u64;
const TILE_HEIGHT: usize = ROW_COUNT + 2 * TILE_MARGIN;
const QUIETEST_DECIBELS: f32 = -100.0;
const LOUDEST_DECIBELS: f32 = -20.0;
const RAMP_STEPS: usize = 256;
const LEGEND_STEPS: usize = 64;
const LEGEND_WIDTH: Rems = Rems(6.0);
const LABELED_HERTZ: [(f32, &str); 6] = [
	(10_000.0, "10k Hz"),
	(3000.0, "3k"),
	(1000.0, "1k"),
	(300.0, "300"),
	(100.0, "100"),
	(LOWEST_AUDIBLE_HERTZ, "20"),
];

/// The levels of the rows of one column, the lowest frequency first.
struct Column {
	mixed_input: Vec<f32>,
	processed_output: Vec<f32>,
}

impl Column {
	fn new(spectrum: &Spectrum) -> Self {
		Self {
			mixed_input: row_levels(&spectrum.mixed_input),
			processed_output: row_levels(&spectrum.processed_output),
		}
	}

	fn levels(&self, signal_tap: SignalTap) -> &[f32] {
		match signal_tap {
			SignalTap::MixedInput => &self.mixed_input,
			SignalTap::ProcessedOutput => &self.processed_output,
		}
	}
}

fn row_levels(bin_levels: &[f32]) -> Vec<f32> {
	(0..ROW_COUNT)
		.map(|row| {
			level_between(
				bin_levels,
				frequency_at(row as f32 / ROW_COUNT as f32),
				frequency_at((row + 1) as f32 / ROW_COUNT as f32),
			)
		})
		.collect()
}

#[derive(Clone)]
struct Tile {
	index: u64,
	/// The columns that the image holds, with the right margin.
	column_count: u64,
	image: Arc<RenderImage>,
}

pub struct SpectrogramHistory {
	columns: VecDeque<Column>,
	playhead: Playhead,
	tiles: Vec<Tile>,
	tile_signal_tap: SignalTap,
	retired_images: Vec<Arc<RenderImage>>,
}

impl SpectrogramHistory {
	pub fn new() -> Self {
		Self {
			columns: VecDeque::with_capacity(CAPACITY_COLUMNS),
			playhead: Playhead::new(COLUMNS_PER_SECOND),
			tiles: Vec::new(),
			tile_signal_tap: SignalTap::default(),
			retired_images: Vec::new(),
		}
	}

	pub fn push(&mut self, spectrum: &Spectrum) {
		if self.columns.len() == CAPACITY_COLUMNS {
			self.columns.pop_front();
		}
		self.columns.push_back(Column::new(spectrum));
		self.playhead.receive_column();
	}

	/// Forgets the columns before a pause of the analysis, so that the plot never
	/// joins two times.
	pub fn clear(&mut self) {
		self.columns.clear();
		self.retire_tiles(|_| true);
	}

	pub fn advance(&mut self, seconds: f64, block_size: usize) {
		let wait_samples = block_size + SPECTRUM_HOP_SAMPLES;
		self.playhead
			.advance(seconds, wait_samples as f64 / f64::from(PROCESSING_SAMPLE_RATE));
	}

	/// Builds the image of each tile that has new columns, and of every tile after
	/// the signal tap changes.
	pub fn refresh_tiles(&mut self, signal_tap: SignalTap) {
		if signal_tap != self.tile_signal_tap {
			self.tile_signal_tap = signal_tap;
			self.retire_tiles(|_| true);
		}
		let Some(newest_index) = self.playhead.received_count().checked_sub(1) else {
			return;
		};
		let first_index = self.first_index();
		self.retire_tiles(|tile| (tile.index + 1) * TILE_COLUMNS <= first_index);
		if self.columns.is_empty() {
			return;
		}
		let ramp = color_ramp(signal_tap);
		for tile_index in first_index / TILE_COLUMNS..=newest_index / TILE_COLUMNS {
			let column_count = self.tile_column_count(tile_index);
			let position = self.tiles.iter().position(|tile| tile.index == tile_index);
			if let Some(position) = position {
				if self.tiles[position].column_count == column_count {
					continue;
				}
				let tile = self.tiles.remove(position);
				self.retired_images.push(tile.image);
			}
			let image = self.build_tile_image(tile_index, signal_tap, &ramp);
			self.tiles.push(Tile { index: tile_index, column_count, image });
		}
	}

	/// Removes the images that the plot no longer shows from the GPU.
	pub fn release_retired_images(&mut self, window: &mut Window) {
		for image in self.retired_images.drain(..) {
			// GPUI never fails to remove an image from its atlas.
			let _ = window.drop_image(image);
		}
	}

	fn retire_tiles(&mut self, is_retired: impl Fn(&Tile) -> bool) {
		let (retired, kept): (Vec<Tile>, Vec<Tile>) =
			self.tiles.drain(..).partition(|tile| is_retired(tile));
		self.tiles = kept;
		self.retired_images.extend(retired.into_iter().map(|tile| tile.image));
	}

	fn first_index(&self) -> u64 {
		self.playhead.received_count() - self.columns.len() as u64
	}

	fn tile_column_count(&self, tile_index: u64) -> u64 {
		let tile_start = tile_index * TILE_COLUMNS;
		self.playhead
			.received_count()
			.min(tile_start + TILE_COLUMNS + TILE_MARGIN as u64)
			- tile_start
	}

	fn column(&self, index: u64) -> Option<&Column> {
		let offset = index.checked_sub(self.first_index())?;
		self.columns.get(usize::try_from(offset).ok()?)
	}

	#[expect(
		clippy::cast_possible_truncation,
		clippy::cast_possible_wrap,
		clippy::cast_sign_loss,
		reason = "Column indices and pixel counts are small positive values."
	)]
	fn build_tile_image(
		&self,
		tile_index: u64,
		signal_tap: SignalTap,
		ramp: &[[u8; 4]],
	) -> Arc<RenderImage> {
		let first_index = self.first_index() as i64;
		let newest_index = self.playhead.received_count() as i64 - 1;
		let left_index = (tile_index * TILE_COLUMNS) as i64 - TILE_MARGIN as i64;
		let mut pixels = vec![0; TILE_WIDTH as usize * TILE_HEIGHT * 4];
		for x in 0..TILE_WIDTH as usize {
			let index = (left_index + x as i64).clamp(first_index, newest_index);
			let Some(column) = self.column(index as u64) else {
				continue;
			};
			let levels = column.levels(signal_tap);
			for y in 0..TILE_HEIGHT {
				let row = (TILE_HEIGHT - 1 - y)
					.saturating_sub(TILE_MARGIN)
					.min(ROW_COUNT - 1);
				let offset = (y * TILE_WIDTH as usize + x) * 4;
				pixels[offset..offset + 4]
					.copy_from_slice(&ramp[ramp_step(levels[row])]);
			}
		}
		let buffer = RgbaImage::from_raw(TILE_WIDTH as u32, TILE_HEIGHT as u32, pixels)
			.expect("The pixels fill the tile exactly");
		Arc::new(RenderImage::new([Frame::new(buffer)]))
	}

	fn level_at(&self, pointer: PlotPointer, signal_tap: SignalTap) -> Option<f32> {
		let index =
			self.playhead.position() - f64::from(1.0 - pointer.x) * WINDOW_COLUMNS;
		if index < 0.0 {
			return None;
		}
		#[expect(
			clippy::cast_possible_truncation,
			clippy::cast_sign_loss,
			reason = "Column indices and rows are small positive values."
		)]
		let (index, row) = (
			index.floor() as u64,
			((1.0 - pointer.y) * ROW_COUNT as f32).clamp(0.0, ROW_COUNT as f32 - 1.0)
				as usize,
		);
		Some(self.column(index)?.levels(signal_tap)[row])
	}
}

pub fn spectrogram_view(history: &SpectrogramHistory) -> Div {
	let tiles = history.tiles.clone();
	let playhead = history.playhead.position();
	let plot = canvas(
		|_, _, _| {},
		move |bounds, (), window, _| paint_tiles(bounds, &tiles, playhead, window),
	);
	div().size_full().child(plot.size_full())
}

#[expect(
	clippy::cast_possible_truncation,
	reason = "Column offsets on the plot fit f32."
)]
fn paint_tiles(
	bounds: Bounds<Pixels>,
	tiles: &[Tile],
	playhead: f64,
	window: &mut Window,
) {
	let column_width = bounds.size.width / WINDOW_COLUMNS as f32;
	let row_height = bounds.size.height / ROW_COUNT as f32;
	let column_left =
		|index: f64| bounds.right() - column_width * (playhead - index) as f32;
	for tile in tiles {
		let tile_start = tile.index * TILE_COLUMNS;
		let shown_end = tile_start + tile.column_count.min(TILE_COLUMNS);
		let shown_left = column_left(tile_start as f64);
		let shown_right = column_left(shown_end as f64);
		if shown_right <= bounds.left() || shown_left >= bounds.right() {
			continue;
		}
		let shown = Bounds::from_corners(
			point(shown_left.max(bounds.left()), bounds.top()),
			point(shown_right.min(bounds.right()), bounds.bottom()),
		);
		let margin = TILE_MARGIN as f32;
		let image_bounds = Bounds {
			origin: point(
				shown_left - column_width * margin,
				bounds.top() - row_height * margin,
			),
			size: size(
				column_width * TILE_WIDTH as f32,
				row_height * TILE_HEIGHT as f32,
			),
		};
		window.with_content_mask(Some(ContentMask { bounds: shown }), |window| {
			// An image that does not fit the atlas is not painted in this frame.
			let _ = window.paint_image(
				image_bounds,
				Corners::default(),
				Arc::clone(&tile.image),
				0,
				false,
			);
		});
	}
}

pub fn spectrogram_frequency_labels() -> Vec<AxisLabel> {
	LABELED_HERTZ
		.into_iter()
		.map(|(frequency, text)| {
			AxisLabel::new(1.0 - frequency_fraction(frequency), text)
		})
		.collect()
}

pub fn spectrogram_time_labels() -> Vec<AxisLabel> {
	time_labels(WINDOW_SECONDS)
}

pub fn spectrogram_readout(
	history: &SpectrogramHistory,
	pointer: PlotPointer,
	signal_tap: SignalTap,
) -> String {
	let level = history
		.level_at(pointer, signal_tap)
		.map_or_else(|| "-inf dB".to_owned(), level_text);
	format!(
		"{} · {} · {} {level}",
		frequency_text(frequency_at(1.0 - pointer.y)),
		seconds_ago_text(pointer.x, WINDOW_SECONDS),
		tap_name(signal_tap),
	)
}

fn tap_name(signal_tap: SignalTap) -> &'static str {
	match signal_tap {
		SignalTap::MixedInput => "In",
		SignalTap::ProcessedOutput => "Out",
	}
}

/// The colors of the levels from the quietest to the loudest, with the scale.
pub fn spectrogram_legend(signal_tap: SignalTap) -> Div {
	let ramp = color_ramp(signal_tap);
	let gradient = canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			let step_width = bounds.size.width / LEGEND_STEPS as f32;
			for step in 0..LEGEND_STEPS {
				let [blue, green, red, _] =
					ramp[step * (RAMP_STEPS - 1) / (LEGEND_STEPS - 1)];
				let color = Rgba {
					r: f32::from(red) / 255.0,
					g: f32::from(green) / 255.0,
					b: f32::from(blue) / 255.0,
					a: 1.0,
				};
				let quad = Bounds {
					origin: point(
						bounds.left() + step_width * step as f32,
						bounds.top(),
					),
					size: size(step_width + theme::LINE_WIDTH, bounds.size.height),
				};
				window.paint_quad(fill(quad, color));
			}
		},
	);
	div()
		.flex()
		.items_center()
		.gap_1()
		.child(axis_text(format!("{QUIETEST_DECIBELS:.0}")))
		.child(
			div()
				.w(LEGEND_WIDTH)
				.h(theme::METER_HEIGHT)
				.border_1()
				.border_color(theme::border())
				.child(gradient.size_full()),
		)
		.child(axis_text(format!("{LOUDEST_DECIBELS:.0} dB")))
}

/// Ramps from the plot background to the color of the signal tap and then to the
/// text color, so that the lightness rises with the level.
fn color_ramp(signal_tap: SignalTap) -> Vec<[u8; 4]> {
	let stops = match signal_tap {
		SignalTap::MixedInput => [
			theme::inset(),
			theme::border_strong(),
			theme::waveform_input(),
			theme::text(),
		],
		SignalTap::ProcessedOutput => [
			theme::inset(),
			theme::accent_fill(),
			Rgba { a: 1.0, ..theme::waveform_output() },
			theme::text(),
		],
	};
	let segment_count = stops.len() - 1;
	(0..RAMP_STEPS)
		.map(|step| {
			let position = step as f32 / (RAMP_STEPS - 1) as f32 * segment_count as f32;
			#[expect(
				clippy::cast_possible_truncation,
				clippy::cast_sign_loss,
				reason = "The segment is a small positive index."
			)]
			let segment = (position as usize).min(segment_count - 1);
			let share = position - segment as f32;
			let (low, high) = (stops[segment], stops[segment + 1]);
			let channel = |low: f32, high: f32| {
				#[expect(
					clippy::cast_possible_truncation,
					clippy::cast_sign_loss,
					reason = "A color channel is from 0 to 255."
				)]
				let value = ((low + (high - low) * share) * 255.0).round() as u8;
				value
			};
			// GPUI takes the pixels of an image in BGRA order.
			[
				channel(low.b, high.b),
				channel(low.g, high.g),
				channel(low.r, high.r),
				u8::MAX,
			]
		})
		.collect()
}

#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "The step is from 0 to 255."
)]
fn ramp_step(decibels: f32) -> usize {
	let share = ((decibels - QUIETEST_DECIBELS)
		/ (LOUDEST_DECIBELS - QUIETEST_DECIBELS))
		.clamp(0.0, 1.0);
	(share * (RAMP_STEPS - 1) as f32).round() as usize
}
