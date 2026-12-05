use mic_processor::engine::{ChannelMix, InvalidChannelWeight};

fn assert_percentages(actual: &[f32], expected: &[f32]) {
	assert_eq!(actual.len(), expected.len());
	for (actual, expected) in actual.iter().zip(expected) {
		assert!((actual - expected).abs() < 1e-4, "{actual:?} is not {expected:?}");
	}
}

#[test]
fn nonzero_weights_scale_to_100_percent() {
	let mix = ChannelMix::from_weights(vec![30.0, 10.0]).unwrap();

	assert_percentages(&mix.effective_percentages(), &[75.0, 25.0]);
}

#[test]
fn zero_weights_give_silence() {
	let mix = ChannelMix::from_weights(vec![0.0, 0.0, 0.0]).unwrap();

	assert_percentages(&mix.effective_percentages(), &[0.0, 0.0, 0.0]);
}

#[test]
fn equal_mix_shares_every_channel() {
	assert_percentages(
		&ChannelMix::equal(3).effective_percentages(),
		&[100.0 / 3.0; 3],
	);
}

#[test]
fn saved_mix_is_kept_only_for_its_channel_count() {
	let saved = ChannelMix::single_channel(1, 2);

	assert_eq!(ChannelMix::saved_or_equal(Some(&saved), 2), saved);
	assert_eq!(ChannelMix::saved_or_equal(Some(&saved), 4), ChannelMix::equal(4));
	assert_eq!(ChannelMix::saved_or_equal(None, 1), ChannelMix::equal(1));
}

#[test]
fn single_channel_mix_takes_only_that_channel() {
	let right_only = ChannelMix::single_channel(1, 2);

	assert_percentages(&right_only.effective_percentages(), &[0.0, 100.0]);
}

#[test]
fn weights_outside_0_to_100_are_rejected() {
	for (weights, invalid_channel) in [
		(vec![50.0, 100.5], 1),
		(vec![-1.0, 50.0], 0),
		(vec![50.0, 50.0, f32::NAN], 2),
		(vec![f32::INFINITY], 0),
	] {
		assert_eq!(
			ChannelMix::from_weights(weights),
			Err(InvalidChannelWeight { channel_index: invalid_channel })
		);
	}
}
