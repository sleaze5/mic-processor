use std::borrow::Cow;

use gpui::{App, AssetSource, Result, SharedString};
use mic_processor::dsp::EffectKind;

const REGULAR_FONT: &[u8] = include_bytes!("../../assets/fonts/Geist-Regular.ttf");
const MEDIUM_FONT: &[u8] = include_bytes!("../../assets/fonts/Geist-Medium.ttf");

macro_rules! icons {
	($($name:ident = $file:literal,)*) => {
		#[derive(Clone, Copy, Debug, PartialEq, Eq)]
		pub enum Icon {
			$($name,)*
		}

		impl Icon {
			pub fn path(self) -> &'static str {
				match self {
					$(Self::$name => $file,)*
				}
			}
		}

		const ICONS: &[(&str, &[u8])] = &[
			$(($file, include_bytes!(concat!("../../assets/icons/", $file))),)*
		];
	};
}

icons! {
	Add = "add.svg",
	BandPass = "band-pass.svg",
	BlockSize = "block-size.svg",
	CaptureMode = "capture-mode.svg",
	ChannelMix = "channel-mix.svg",
	Check = "check.svg",
	ChevronDown = "chevron-down.svg",
	ChevronRight = "chevron-right.svg",
	Close = "close.svg",
	Compressor = "compressor.svg",
	Copy = "copy.svg",
	DeEsser = "de-esser.svg",
	DeepFilterNetSuppression = "deep-filter-net-suppression.svg",
	DefaultDevice = "default-device.svg",
	Drag = "drag.svg",
	Headphones = "headphones.svg",
	HighPass = "high-pass.svg",
	HighShelf = "high-shelf.svg",
	Info = "info.svg",
	Keyboard = "keyboard.svg",
	Latency = "latency.svg",
	Leveler = "leveler.svg",
	Lock = "lock.svg",
	LockOpen = "lock-open.svg",
	LowPass = "low-pass.svg",
	LowShelf = "low-shelf.svg",
	Maximize = "maximize.svg",
	Microphone = "microphone.svg",
	MicrophoneOff = "microphone-off.svg",
	Minimize = "minimize.svg",
	More = "more.svg",
	MoveDown = "move-down.svg",
	MoveUp = "move-up.svg",
	NoiseGate = "noise-gate.svg",
	NoiseSuppression = "noise-suppression.svg",
	Notch = "notch.svg",
	OpenExternal = "open-external.svg",
	ParametricEq = "parametric-eq.svg",
	Paste = "paste.svg",
	Peaking = "peaking.svg",
	Plugin = "plugin.svg",
	Power = "power.svg",
	Preamp = "preamp.svg",
	Refresh = "refresh.svg",
	Remove = "remove.svg",
	Reset = "reset.svg",
	Restore = "restore.svg",
	Speaker = "speaker.svg",
	TruePeakLimiter = "true-peak-limiter.svg",
	Volume = "volume.svg",
	VolumeOff = "volume-off.svg",
	Warning = "warning.svg",
	Weights = "weights.svg",
}

impl From<EffectKind> for Icon {
	fn from(kind: EffectKind) -> Self {
		match kind {
			EffectKind::Preamp => Self::Preamp,
			EffectKind::ParametricEq => Self::ParametricEq,
			EffectKind::Leveler => Self::Leveler,
			EffectKind::Compressor => Self::Compressor,
			EffectKind::TruePeakLimiter => Self::TruePeakLimiter,
			EffectKind::NoiseGate => Self::NoiseGate,
			EffectKind::NoiseSuppression => Self::NoiseSuppression,
			EffectKind::DeepFilterNetSuppression => Self::DeepFilterNetSuppression,
			EffectKind::DeEsser => Self::DeEsser,
		}
	}
}

/// The icons, which GPUI finds by the name of their file.
pub struct Assets;

impl AssetSource for Assets {
	fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
		let icon = ICONS.iter().find(|(file, _)| *file == path);
		Ok(icon.map(|(_, svg)| Cow::Borrowed(*svg)))
	}

	fn list(&self, _: &str) -> Result<Vec<SharedString>> {
		Ok(ICONS.iter().map(|(file, _)| (*file).into()).collect())
	}
}

pub fn load_fonts(cx: &App) -> Result<()> {
	cx.text_system().add_fonts([REGULAR_FONT, MEDIUM_FONT].map(Cow::Borrowed).into())
}
