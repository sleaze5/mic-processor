use std::sync::LazyLock;

use mic_processor::dsp::{Parameter, ParameterValues, Unit};

static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	vec![
		Parameter::number("gain", "Gain", Unit::Decibels, (-60.0, 24.0), 0.0),
		Parameter::number(
			"frequency",
			"Frequency",
			Unit::Hertz,
			(20.0, 20_000.0),
			1000.0,
		)
		.logarithmic()
		.with_decimals(0),
		Parameter::choice(
			"mode",
			"Mode",
			&["Gate", "Expander"],
			&["gate", "expander"],
			0,
		),
		Parameter::switch("invert", "Invert", false),
	]
});
const GAIN: usize = 0;
const FREQUENCY: usize = 1;
const MODE: usize = 2;
const INVERT: usize = 3;

#[test]
fn values_outside_of_the_range_never_reach_the_effect() {
	let values = ParameterValues::new(&PARAMETERS);
	for (index, written, expected) in [
		(GAIN, 100.0, 24.0),
		(GAIN, f32::NEG_INFINITY, -60.0),
		(GAIN, f32::NAN, -60.0),
		(MODE, 7.0, 1.0),
		(MODE, 0.4, 0.0),
		(INVERT, 0.7, 1.0),
	] {
		values.set(index, written);

		assert_eq!(values.get(index).to_bits(), f32::to_bits(expected), "{written}");
	}
}

#[test]
fn logarithmic_slider_puts_the_geometric_mean_in_the_middle() {
	// The geometric mean of 20 Hz and 20 kHz is 632.5 Hz.
	assert_eq!(PARAMETERS[FREQUENCY].value_at(0.5).to_bits(), 632.0_f32.to_bits());
	assert_eq!(PARAMETERS[FREQUENCY].value_at(0.0).to_bits(), 20.0_f32.to_bits());
	assert_eq!(PARAMETERS[FREQUENCY].value_at(1.0).to_bits(), 20_000.0_f32.to_bits());
	assert!((PARAMETERS[FREQUENCY].fraction_of(632.455) - 0.5).abs() < 1e-4);
}

#[test]
fn typed_texts_become_valid_values() {
	for (index, text, expected) in [
		(GAIN, "-6.5", Some(-6.5)),
		(GAIN, " -6,5 dB ", Some(-6.5)),
		(GAIN, "+3", Some(3.0)),
		(GAIN, "99", Some(24.0)),
		(GAIN, "loud", None),
		(GAIN, "", None),
		(FREQUENCY, "1.5k", Some(1500.0)),
		(FREQUENCY, "2 kHz", Some(2000.0)),
		(FREQUENCY, "440 Hz", Some(440.0)),
	] {
		assert_eq!(PARAMETERS[index].parse(text), expected, "{text}");
	}
}

#[test]
fn parameter_has_a_meaning_only_with_its_choice() {
	static DEPENDENT: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
		vec![
			Parameter::choice(
				"mode",
				"Mode",
				&["Gate", "Expander"],
				&["gate", "expander"],
				0,
			),
			Parameter::number("ratio", "Ratio", Unit::Ratio, (1.0, 20.0), 3.0)
				.active_when("mode", 1),
		]
	});
	let values = ParameterValues::new(&DEPENDENT);

	assert!(!values.is_active(1));
	values.set(0, 1.0);
	assert!(values.is_active(1));
	assert!(values.is_active(0));
}
