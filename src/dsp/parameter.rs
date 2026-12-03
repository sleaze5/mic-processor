use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// What a number means, for its text and its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
	Decibels,
	DecibelsFullScale,
	DecibelsTruePeak,
	/// Loudness in loudness units relative to full scale, as ITU-R BS.1770
	/// measures it.
	LoudnessUnitsFullScale,
	Hertz,
	Milliseconds,
	Seconds,
	Octaves,
	Percent,
	/// A compression ratio, such as "4.0:1".
	Ratio,
	None,
}

impl Unit {
	pub fn symbol(self) -> &'static str {
		match self {
			Self::Decibels => "dB",
			Self::DecibelsFullScale => "dBFS",
			Self::DecibelsTruePeak => "dBTP",
			Self::Hertz => "Hz",
			Self::Milliseconds => "ms",
			Self::Seconds => "s",
			Self::LoudnessUnitsFullScale => "LUFS",
			Self::Octaves => "oct",
			Self::Percent => "%",
			Self::Ratio => ":1",
			Self::None => "",
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
	Linear,
	/// Equal distances are equal ratios, such as for frequencies.
	Logarithmic,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParameterKind {
	Number {
		minimum: f32,
		maximum: f32,
		unit: Unit,
		scale: Scale,
		decimal_count: usize,
	},
	/// The value is the index of an option.
	Choice(&'static [&'static str]),
	/// The value is 0 or 1.
	Switch,
}

/// One control of an effect. A value outside of its range never reaches the
/// audio thread.
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
	/// The stable name in profiles.
	pub key: String,
	pub label: &'static str,
	/// The heading above related parameters, or an empty text.
	pub group: &'static str,
	pub description: &'static str,
	/// What each option of a choice does, or nothing.
	pub option_descriptions: &'static [&'static str],
	pub kind: ParameterKind,
	pub default: f32,
	/// The choice parameter, by its key, and the option that gives this one a
	/// meaning. Otherwise it always has one.
	pub active_when: Option<(&'static str, usize)>,
	/// A change adds or removes delay, so the effect must be prepared again.
	pub can_change_latency: bool,
	/// Presets set it. A setting that keeps the sound, such as a latency mode,
	/// stays as the user chose it.
	pub is_in_presets: bool,
}

impl Parameter {
	pub fn number(
		key: impl Into<String>,
		label: &'static str,
		unit: Unit,
		(minimum, maximum): (f32, f32),
		default: f32,
	) -> Self {
		let kind = ParameterKind::Number {
			minimum,
			maximum,
			unit,
			scale: Scale::Linear,
			decimal_count: 1,
		};
		Self::new(key, label, kind, default)
	}

	pub fn choice(
		key: impl Into<String>,
		label: &'static str,
		options: &'static [&'static str],
		default: usize,
	) -> Self {
		Self::new(key, label, ParameterKind::Choice(options), default as f32)
	}

	pub fn switch(
		key: impl Into<String>,
		label: &'static str,
		is_on_by_default: bool,
	) -> Self {
		Self::new(key, label, ParameterKind::Switch, f32::from(is_on_by_default))
	}

	fn new(
		key: impl Into<String>,
		label: &'static str,
		kind: ParameterKind,
		default: f32,
	) -> Self {
		Self {
			key: key.into(),
			label,
			group: "",
			description: "",
			option_descriptions: &[],
			kind,
			default,
			active_when: None,
			can_change_latency: false,
			is_in_presets: true,
		}
	}

	#[must_use]
	pub fn logarithmic(mut self) -> Self {
		if let ParameterKind::Number { scale, .. } = &mut self.kind {
			*scale = Scale::Logarithmic;
		}
		self
	}

	#[must_use]
	pub fn with_decimals(mut self, decimal_count: usize) -> Self {
		if let ParameterKind::Number { decimal_count: current_decimal_count, .. } =
			&mut self.kind
		{
			*current_decimal_count = decimal_count;
		}
		self
	}

	#[must_use]
	pub fn in_group(mut self, group: &'static str) -> Self {
		self.group = group;
		self
	}

	#[must_use]
	pub fn described(mut self, description: &'static str) -> Self {
		self.description = description;
		self
	}

	#[must_use]
	pub fn describing_options(mut self, descriptions: &'static [&'static str]) -> Self {
		self.option_descriptions = descriptions;
		self
	}

	#[must_use]
	pub fn active_when(mut self, choice_key: &'static str, option: usize) -> Self {
		self.active_when = Some((choice_key, option));
		self
	}

	#[must_use]
	pub fn changing_latency(mut self) -> Self {
		self.can_change_latency = true;
		self
	}

	#[must_use]
	pub fn outside_presets(mut self) -> Self {
		self.is_in_presets = false;
		self
	}

	/// The closest valid value, or `None` when the value is not a number.
	fn validate(&self, value: f32) -> Option<f32> {
		if value.is_nan() {
			return None;
		}
		Some(match self.kind {
			ParameterKind::Number { minimum, maximum, .. } => {
				value.clamp(minimum, maximum)
			},
			ParameterKind::Choice(options) => {
				value.round().clamp(0.0, options.len().saturating_sub(1) as f32)
			},
			ParameterKind::Switch => f32::from(value >= 0.5),
		})
	}

	/// The position of a value on a slider, from 0 to 1.
	pub fn fraction_of(&self, value: f32) -> f32 {
		match self.kind {
			ParameterKind::Number { minimum, maximum, scale, .. } => match scale {
				Scale::Linear => (value - minimum) / (maximum - minimum),
				Scale::Logarithmic => (value / minimum).ln() / (maximum / minimum).ln(),
			},
			ParameterKind::Choice(options) => {
				value / options.len().saturating_sub(1).max(1) as f32
			},
			ParameterKind::Switch => value,
		}
	}

	/// The value at a slider position, rounded to the decimals of its text.
	pub fn value_at(&self, fraction: f32) -> f32 {
		let fraction = fraction.clamp(0.0, 1.0);
		match self.kind {
			ParameterKind::Number {
				minimum, maximum, scale, decimal_count, ..
			} => {
				let value = match scale {
					Scale::Linear => minimum + fraction * (maximum - minimum),
					Scale::Logarithmic => minimum * (maximum / minimum).powf(fraction),
				};
				let step_count = 10_f32.powi(i32::try_from(decimal_count).unwrap_or(0));
				((value * step_count).round() / step_count).clamp(minimum, maximum)
			},
			ParameterKind::Choice(options) => {
				(fraction * options.len().saturating_sub(1) as f32).round()
			},
			ParameterKind::Switch => fraction.round(),
		}
	}

	/// The value without its unit, such as "-12.0" or an option.
	pub fn format_value(&self, value: f32) -> String {
		match self.kind {
			ParameterKind::Number { decimal_count, .. } => {
				format!("{value:.decimal_count$}")
			},
			ParameterKind::Choice(options) => {
				options.get(to_index(value)).copied().unwrap_or_default().to_owned()
			},
			ParameterKind::Switch => if value >= 0.5 { "On" } else { "Off" }.to_owned(),
		}
	}

	/// The value with its unit, such as "6.0 dB" or "4.0:1".
	pub fn format_value_with_unit(&self, value: f32) -> String {
		let number = self.format_value(value);
		match self.kind {
			ParameterKind::Number { unit: Unit::Ratio, .. } => {
				format!("{number}{}", Unit::Ratio.symbol())
			},
			ParameterKind::Number { unit: Unit::None, .. } => number,
			ParameterKind::Number { unit, .. } => format!("{number} {}", unit.symbol()),
			_ => number,
		}
	}

	/// The valid value that a typed text means. It accepts a comma as the decimal
	/// point, a unit after the number, and "k" for a factor of 1000.
	pub fn parse(&self, text: &str) -> Option<f32> {
		let text = text.trim().replace(',', ".");
		let number_length = text
			.find(|character: char| !matches!(character, '0'..='9' | '.' | '-' | '+'))
			.unwrap_or(text.len());
		let number: f32 = text[..number_length].parse().ok()?;
		let has_kilo_prefix =
			text[number_length..].trim_start().to_ascii_lowercase().starts_with('k');
		self.validate(if has_kilo_prefix { number * 1000.0 } else { number })
	}
}

/// The current values of the parameters of one effect. The UI thread writes them
/// and the audio thread reads them. Each `f32` is stored as its bits.
pub struct ParameterValues {
	parameters: &'static [Parameter],
	values: Box<[AtomicU32]>,
}

impl ParameterValues {
	pub fn new(parameters: &'static [Parameter]) -> Self {
		Self {
			parameters,
			values: parameters
				.iter()
				.map(|parameter| AtomicU32::new(parameter.default.to_bits()))
				.collect(),
		}
	}

	pub fn parameters(&self) -> &'static [Parameter] {
		self.parameters
	}

	pub fn get(&self, index: usize) -> f32 {
		f32::from_bits(self.values[index].load(Relaxed))
	}

	pub fn is_on(&self, index: usize) -> bool {
		self.get(index) >= 0.5
	}

	/// Whether the parameter has a meaning with the current choices.
	pub fn is_active(&self, index: usize) -> bool {
		self.parameters[index].active_when.is_none_or(|(choice_key, option)| {
			self.parameters
				.iter()
				.position(|parameter| parameter.key == choice_key)
				.is_some_and(|choice| self.choice(choice) == option)
		})
	}

	/// The index of the selected option.
	pub fn choice(&self, index: usize) -> usize {
		to_index(self.get(index))
	}

	/// Stores the closest valid value. A value that is not a number changes
	/// nothing.
	pub fn set(&self, index: usize, value: f32) {
		if let Some(value) = self.parameters[index].validate(value) {
			self.values[index].store(value.to_bits(), Relaxed);
		}
	}

	pub fn reset(&self, index: usize) {
		self.set(index, self.parameters[index].default);
	}

	pub fn reset_all(&self) {
		for index in 0..self.parameters.len() {
			self.reset(index);
		}
	}

	pub fn has_only_defaults(&self) -> bool {
		self.parameters.iter().enumerate().all(|(index, parameter)| {
			self.get(index).to_bits() == parameter.default.to_bits()
		})
	}
}

#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "Validation keeps an option index small and not negative."
)]
fn to_index(value: f32) -> usize {
	value.round() as usize
}
