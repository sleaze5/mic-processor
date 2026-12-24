use std::mem;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
	Context, Div, Entity, Pixels, Size, StyleRefinement, WeakEntity, Window, div,
	prelude::*, px,
};

use super::controls::measure_bounds;
use super::layout::WindowLayout;
use super::{MainWindow, MeasuredBounds};
use crate::chain_editor::EffectKey;

/// How soon a part shows a state that changes by itself, such as the latency.
const REDRAW_INTERVAL: Duration = Duration::from_millis(400);

/// A part of the window that looks the same while only the levels change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum StillPart {
	ProfileBar,
	Input,
	ChannelMix,
	Output,
	VirtualMicrophone,
	Monitoring,
	Latency,
	AppSettings,
	EffectTitle(EffectKey),
	EffectActions(EffectKey),
	EffectControls(EffectKey),
}

impl StillPart {
	fn effect(self) -> Option<EffectKey> {
		match self {
			Self::EffectTitle(key)
			| Self::EffectActions(key)
			| Self::EffectControls(key) => Some(key),
			_ => None,
		}
	}
}

struct StillView {
	main_window: WeakEntity<MainWindow>,
	part: StillPart,
	/// The place that the part needs, also when it got more or less.
	bounds: MeasuredBounds,
}

impl Render for StillView {
	fn render(
		&mut self,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> impl IntoElement {
		let part = self.main_window.update(cx, |main_window, cx| {
			main_window.render_still_part(self.part, window, cx)
		});
		div()
			.relative()
			.flex()
			.flex_col()
			.w_full()
			.child(measure_bounds(Rc::clone(&self.bounds)))
			// The main window contains this view, so the part is always there.
			.children(part.ok())
	}
}

struct StillPlace {
	part: StillPart,
	view: Entity<StillView>,
	bounds: MeasuredBounds,
}

/// Decides which frames draw the still parts again. A frame for the levels reuses
/// them, so that the meters and the plots stay smooth with little processor time.
#[derive(Default)]
pub(super) struct StillParts {
	places: Vec<StillPlace>,
	is_level_frame_requested: bool,
	has_changed: bool,
	/// The parts keep their places. Otherwise the layout measures them again.
	are_placed: bool,
	next_redraw: usize,
	last_redraw: Option<Instant>,
	viewport: Size<Pixels>,
}

impl StillParts {
	/// The next notification of the main window comes from the frame clock, not from
	/// a change.
	pub fn request_level_frame(&mut self, cx: &mut Context<MainWindow>) {
		self.is_level_frame_requested = true;
		self.redraw_in_turn(cx);
	}

	/// Draws only a few parts again in each frame, so that no frame takes long.
	fn redraw_in_turn(&mut self, cx: &mut Context<MainWindow>) {
		let count = self.places.len();
		let elapsed = self.last_redraw.map_or(REDRAW_INTERVAL, |last| last.elapsed());
		let turns = elapsed.as_secs_f32() / REDRAW_INTERVAL.as_secs_f32();
		let due =
			(0..count).take_while(|turn| (turn + 1) as f32 <= turns * count as f32);
		let due_count = due.count();
		if due_count == 0 {
			return;
		}
		self.last_redraw = Some(Instant::now());
		for turn in 0..due_count {
			let place = &self.places[(self.next_redraw + turn) % count];
			place.view.update(cx, |_, cx| cx.notify());
		}
		self.next_redraw = (self.next_redraw + due_count) % count;
	}

	pub fn follow_notification(&mut self) {
		if !mem::take(&mut self.is_level_frame_requested) {
			self.has_changed = true;
		}
	}

	/// Returns whether this frame draws every still part again.
	pub fn start_frame(&mut self, window: &Window) -> bool {
		let viewport = window.viewport_size();
		let has_resized = mem::replace(&mut self.viewport, viewport) != viewport;
		let has_changed = mem::take(&mut self.has_changed);
		// A reused part is missing in the tree that screen readers get.
		self.are_placed = !has_changed && !has_resized && !window.is_a11y_active();
		!self.are_placed
	}

	pub fn forget_effect(&mut self, key: EffectKey) {
		self.places.retain(|place| place.part.effect() != Some(key));
	}

	pub fn forget_effects(&mut self) {
		self.places.retain(|place| place.part.effect().is_none());
	}
}

impl MainWindow {
	/// The place of a part, which keeps its size while a frame reuses the part.
	pub(super) fn still(&mut self, part: StillPart, cx: &mut Context<Self>) -> Div {
		let places = &mut self.still_parts.places;
		let index =
			places.iter().position(|place| place.part == part).unwrap_or_else(|| {
				let main_window = cx.weak_entity();
				let bounds = MeasuredBounds::default();
				let view_bounds = Rc::clone(&bounds);
				let view =
					cx.new(|_| StillView { main_window, part, bounds: view_bounds });
				places.push(StillPlace { part, view, bounds });
				places.len() - 1
			});
		let (view, height) =
			(places[index].view.clone(), places[index].bounds.get().size.height);
		let place = div().flex().flex_none().flex_col();
		if self.still_parts.are_placed && height > px(0.0) {
			place.child(view.cached(StyleRefinement::default().w_full().h(height)))
		} else {
			place.child(view)
		}
	}

	fn render_still_part(
		&mut self,
		part: StillPart,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		match part {
			StillPart::ProfileBar => self.render_profile_bar(cx),
			StillPart::Input => self.render_input(window, cx),
			StillPart::ChannelMix => self.render_channel_mix(cx),
			StillPart::Output => self.render_output(window, cx),
			StillPart::Monitoring => self.render_monitoring(window, cx),
			StillPart::VirtualMicrophone => self.render_virtual_microphone(window, cx),
			StillPart::Latency => self.render_latency(window, cx),
			StillPart::AppSettings => self.render_app_settings(cx),
			StillPart::EffectTitle(key) => self
				.effect_view(key)
				.map_or_else(div, |view| self.render_effect_title(&view, window, cx)),
			StillPart::EffectActions(key) => self
				.effect_view(key)
				.map_or_else(div, |view| self.render_effect_actions(&view, window, cx)),
			StillPart::EffectControls(key) => {
				let width = WindowLayout::of(window).effect_width;
				self.effect_view(key).map_or_else(div, |view| {
					self.render_effect_controls(&view, width, window, cx)
				})
			},
		}
	}
}
