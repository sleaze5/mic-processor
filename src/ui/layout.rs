use gpui::{
	BorrowAppContext, Context, Div, Pixels, Role, ScrollHandle, Stateful, Window, div,
	point, prelude::*, px, relative,
};
use mic_processor::metadata;

use super::controls::{before_press, scroll_indicator};
use super::effect_section::EffectView;
use super::help::HelpArea;
use super::keyboard::KeyboardNavigation;
use super::still_part::StillPart;
use super::{MainWindow, tabular_digits, theme};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Columns {
	One,
	Two,
	Three,
}

/// Which parts fit side by side, and which keep their place while the rest scrolls.
#[derive(Clone, Copy)]
pub(super) struct WindowLayout {
	columns: Columns,
	/// The signals and the bar of the effects stay above the effects.
	are_signals_fixed: bool,
	/// The profile bar, the help, and the status bar stay at the edges.
	are_bars_fixed: bool,
	/// The space for an effect, inside its padding.
	pub effect_width: Pixels,
}

impl WindowLayout {
	pub fn of(window: &Window) -> Self {
		let rem_size = window.rem_size();
		let viewport = window.viewport_size();
		let columns = if viewport.width
			>= theme::THREE_COLUMNS_MIN_WIDTH.to_pixels(rem_size)
		{
			Columns::Three
		} else if viewport.width >= theme::TWO_COLUMNS_MIN_WIDTH.to_pixels(rem_size) {
			Columns::Two
		} else {
			Columns::One
		};
		let pane_count = match columns {
			Columns::One => 0.0,
			Columns::Two => 1.0,
			Columns::Three => 2.0,
		};
		let panes = theme::PANE_WIDTH.to_pixels(rem_size) * pane_count;
		let padding = theme::PANE_PADDING.to_pixels(rem_size) * 2.0;
		Self {
			columns,
			are_signals_fixed: columns != Columns::One
				&& viewport.height
					>= theme::FIXED_SIGNALS_MIN_HEIGHT.to_pixels(rem_size),
			are_bars_fixed: viewport.height
				>= theme::FIXED_BARS_MIN_HEIGHT.to_pixels(rem_size),
			effect_width: viewport.width - panes - padding,
		}
	}
}

impl MainWindow {
	/// The signals and the effects between the panes.
	fn render_center(
		&mut self,
		layout: WindowLayout,
		views: &[EffectView],
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let signals = self.render_signals(cx);
		let bar = self.render_effects_bar(views, window, cx);
		let effects = self.render_effects(views, layout.effect_width, window, cx);
		let center = div().flex().flex_1().flex_col().min_w_0().h_full();
		if layout.are_signals_fixed {
			center.child(signals).child(bar).child(self.render_scroll(effects, cx))
		} else {
			let content =
				div().flex().flex_col().child(signals).child(bar).child(effects);
			center.child(self.render_scroll(content, cx))
		}
	}

	/// The scroll area with the effects. Scrolling cancels the scroll to an effect.
	fn render_scroll(&self, content: Div, cx: &Context<Self>) -> Div {
		scroll_area("effects", &self.center_scroll, content).on_scroll(cx.listener(
			|main_window, _, _, _| {
				main_window.effect_to_show = None;
			},
		))
	}

	fn render_narrow(
		&mut self,
		layout: WindowLayout,
		views: &[EffectView],
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let content = div()
			.flex()
			.flex_col()
			.when(!layout.are_bars_fixed, |content| {
				content
					.child(self.still(StillPart::ProfileBar, cx))
					.children(self.render_profile_form(cx))
			})
			.child(self.render_signals(cx))
			.child(separated(self.still(StillPart::Input, cx)))
			.child(separated(self.still(StillPart::ChannelMix, cx)))
			.child(self.render_effects_bar(views, window, cx))
			.child(self.render_effects(views, layout.effect_width, window, cx))
			.child(separated(self.still(StillPart::Output, cx)))
			.child(separated(self.still(StillPart::VirtualMicrophone, cx)))
			.child(separated(self.still(StillPart::Monitoring, cx)))
			.child(separated(self.still(StillPart::Latency, cx)))
			.child(self.still(StillPart::AppSettings, cx))
			.when(!layout.are_bars_fixed, |content| {
				content.child(self.render_status_bar())
			});
		div().flex().flex_1().min_w_0().h_full().child(self.render_scroll(content, cx))
	}

	fn render_wide(
		&mut self,
		layout: WindowLayout,
		views: &[EffectView],
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let input = self.still(StillPart::Input, cx);
		let channel_mix = self.still(StillPart::ChannelMix, cx);
		let output = self.still(StillPart::Output, cx);
		let virtual_microphone = self.still(StillPart::VirtualMicrophone, cx);
		let monitoring = self.still(StillPart::Monitoring, cx);
		let latency = self.still(StillPart::Latency, cx);
		let app = self.still(StillPart::AppSettings, cx);
		let center = self.render_center(layout, views, window, cx);
		let pane = || {
			div()
				.flex()
				.flex_none()
				.flex_col()
				.w(theme::PANE_WIDTH)
				.h_full()
				.border_color(theme::separator())
		};
		let columns = div().flex().flex_1().min_w_0().h_full();
		if layout.columns == Columns::Two {
			let left = stacked([
				input,
				channel_mix,
				output,
				virtual_microphone,
				monitoring,
				latency,
				app,
			]);
			return columns
				.child(pane().border_r_1().child(scroll_area(
					"left-pane",
					&self.left_scroll,
					left,
				)))
				.child(center);
		}
		let left = stacked([input, channel_mix, app]);
		let right = stacked([output, virtual_microphone, monitoring, latency]);
		columns
			.child(
				pane()
					.border_r_1()
					.child(scroll_area("left-pane", &self.left_scroll, left))
					.child(Self::render_help(cx).h(theme::HELP_AREA_HEIGHT)),
			)
			.child(center)
			.child(pane().border_l_1().child(scroll_area(
				"right-pane",
				&self.right_scroll,
				right,
			)))
	}

	/// Scrolls to the effect that the user chose or added.
	fn follow_effect_to_show(&mut self, window: &Window) {
		let Some(key) = self.effect_to_show else {
			return;
		};
		let bounds = self.effect_bounds.get(&key).map(|bounds| bounds.get());
		let Some(bounds) = bounds.filter(|bounds| bounds.size.height > px(0.0)) else {
			window.on_next_frame(|window, _| window.refresh());
			return;
		};
		self.effect_to_show = None;
		let scroll = &self.center_scroll;
		let wanted = scroll.offset().y + scroll.bounds().top() - bounds.top();
		let lowest = -scroll.max_offset().y;
		scroll.set_offset(point(px(0.0), wanted.clamp(lowest, px(0.0))));
	}

	fn render_root(cx: &Context<Self>) -> Stateful<Div> {
		div()
			.id("root")
			.role(Role::Application)
			.aria_label(metadata::DISPLAY_NAME)
			.size_full()
			.flex()
			.flex_col()
			.bg(theme::window_background())
			.text_color(theme::text())
			.text_size(theme::TEXT_BODY)
			.font_family(theme::FONT)
			.font_features(tabular_digits())
			.font_weight(theme::WEIGHT_TEXT)
			.line_height(relative(theme::LINE_HEIGHT))
			.child(before_press(
				|main_window: &mut Self, cx| {
					cx.global_mut::<KeyboardNavigation>().hide_focus();
					main_window.commit_value_edit();
					cx.notify();
				},
				cx,
			))
	}
}

/// The sections of a pane below each other, with a line between them.
fn stacked<const COUNT: usize>(sections: [Div; COUNT]) -> Div {
	let last = COUNT - 1;
	div().flex().flex_col().children(sections.into_iter().enumerate().map(
		|(index, section)| {
			if index == last { section } else { separated(section) }
		},
	))
}

fn separated(section: Div) -> Div {
	section.border_b_1().border_color(theme::separator())
}

fn scroll_area(id: &'static str, scroll: &ScrollHandle, content: Div) -> Div {
	div()
		.relative()
		.flex_1()
		.min_w_0()
		.min_h_0()
		.child(
			div()
				.id(id)
				.track_scroll(scroll)
				.size_full()
				.overflow_y_scroll()
				.child(content),
		)
		.child(scroll_indicator(scroll.clone()))
}

impl Render for MainWindow {
	fn render(
		&mut self,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> impl IntoElement {
		self.draw_frame(window, cx);
		self.spectrogram.release_retired_images(window);
		self.follow_effect_to_show(window);
		let is_everything_drawn = self.still_parts.start_frame(window);
		cx.update_global(|area: &mut HelpArea, _| {
			area.start_frame(is_everything_drawn);
		});
		let layout = WindowLayout::of(window);
		let views = self.effect_views();
		let body = if layout.columns == Columns::One {
			self.render_narrow(layout, &views, window, cx)
		} else {
			self.render_wide(layout, &views, window, cx)
		};
		let has_bars = layout.are_bars_fixed || layout.columns != Columns::One;
		Self::render_root(cx)
			.child(self.render_title_bar(window, cx))
			.when(has_bars, |root| {
				root.child(self.still(StillPart::ProfileBar, cx))
					.children(self.render_profile_form(cx))
			})
			.children(self.render_route_notice(cx))
			.children(self.render_action_notice(cx))
			.child(div().flex().flex_1().min_h_0().child(body))
			.when(has_bars, |root| {
				root.when(layout.columns != Columns::Three, |root| {
					root.child(Self::render_help(cx).h(theme::HELP_STRIP_HEIGHT))
				})
				.child(self.render_status_bar())
			})
			.children(self.render_value_drag(window, cx))
	}
}
