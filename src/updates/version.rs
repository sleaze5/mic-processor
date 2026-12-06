use std::cmp::Ordering;

/// A version as Semantic Versioning 2.0.0 orders it. Build metadata does not count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Version {
	core: [u64; 3],
	prerelease: Vec<PrereleaseIdentifier>,
}

// The variant order is the precedence: numeric identifiers come first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PrereleaseIdentifier {
	Numeric(u64),
	Text(String),
}

impl Version {
	/// Reads `MAJOR.MINOR.PATCH`, with an optional `v` before it, `-PRERELEASE`, and
	/// `+BUILD`.
	pub(super) fn parse(text: &str) -> Option<Self> {
		let text = text.strip_prefix('v').unwrap_or(text);
		let text = text.split_once('+').map_or(text, |(version, _)| version);
		let (core, prerelease) = match text.split_once('-') {
			Some((core, prerelease)) => (core, Some(prerelease)),
			None => (text, None),
		};
		let mut numbers = core.split('.').map(|number| number.parse().ok());
		let core = [numbers.next()??, numbers.next()??, numbers.next()??];
		if numbers.next().is_some() {
			return None;
		}
		let prerelease = match prerelease {
			Some(prerelease) => prerelease
				.split('.')
				.map(|identifier| match identifier.parse() {
					Ok(number) => Some(PrereleaseIdentifier::Numeric(number)),
					Err(_) if identifier.is_empty() => None,
					Err(_) => Some(PrereleaseIdentifier::Text(identifier.to_owned())),
				})
				.collect::<Option<_>>()?,
			None => Vec::new(),
		};
		Some(Self { core, prerelease })
	}

	pub(super) fn is_prerelease(&self) -> bool {
		!self.prerelease.is_empty()
	}
}

impl Ord for Version {
	fn cmp(&self, other: &Self) -> Ordering {
		self.core.cmp(&other.core).then_with(|| {
			match (self.is_prerelease(), other.is_prerelease()) {
				(false, true) => Ordering::Greater,
				(true, false) => Ordering::Less,
				_ => self.prerelease.cmp(&other.prerelease),
			}
		})
	}
}

impl PartialOrd for Version {
	fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
		Some(self.cmp(other))
	}
}
