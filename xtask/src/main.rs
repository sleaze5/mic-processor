use std::env;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "Usage: cargo xtask <task>

Tasks:
  check             Run Clippy on all targets with every warning as an error
  check --fix       Apply automatic Clippy fixes, then run check
  fix               Apply automatic Clippy fixes, format the code, run check, then run test
  format            Format the code
  format --check    Check the formatting without changing anything
  test              Run all tests except the hardware tests
  test --hardware   Run all tests, also the hardware tests that need a microphone and VB-CABLE";

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
	let arguments: Vec<String> = env::args().skip(1).collect();
	let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
	let outcome = match arguments.as_slice() {
		["check"] => check(),
		["check", "--fix"] => apply_lint_fixes().and_then(|()| check()),
		["fix"] => fix(),
		["format"] => format(false),
		["format", "--check"] => format(true),
		["test"] => test(false),
		["test", "--hardware"] => test(true),
		_ => Err(USAGE.into()),
	};
	match outcome {
		Ok(()) => ExitCode::SUCCESS,
		Err(error) => {
			eprintln!("{error}");
			ExitCode::FAILURE
		},
	}
}

fn fix() -> Result {
	apply_lint_fixes()?;
	format(false)?;
	check()?;
	test(false)
}

fn apply_lint_fixes() -> Result {
	run_clippy(&[
		"--workspace",
		"--all-targets",
		"--fix",
		"--allow-dirty",
		"--allow-staged",
	])
}

fn check() -> Result {
	run_clippy(&[
		"--workspace",
		"--all-targets",
		"--locked",
		"--",
		"-D",
		"warnings",
	])
}

fn format(is_check_only: bool) -> Result {
	let mut arguments = vec!["fmt", "--all"];
	if is_check_only {
		arguments.push("--check");
	}
	run_cargo(&arguments)
}

const ONE_TEST_AT_A_TIME_ON_SHARED_AUDIO_DEVICES: &str = "--test-threads=1";

fn test(should_include_hardware: bool) -> Result {
	run_cargo(&["test", "--workspace", "--locked"])?;
	if should_include_hardware {
		run_cargo(&[
			"test",
			"--workspace",
			"--locked",
			"--",
			"--ignored",
			ONE_TEST_AT_A_TIME_ON_SHARED_AUDIO_DEVICES,
		])?;
	}
	Ok(())
}

// The app builds only for Windows. Another host checks it with the Windows SDK of cargo-xwin.
fn run_clippy(arguments: &[&str]) -> Result {
	let clippy: &[&str] = if cfg!(windows) {
		&["clippy"]
	} else {
		&["xwin", "clippy", "--target", "x86_64-pc-windows-msvc"]
	};
	run_cargo(&[clippy, arguments].concat())
}

fn run_cargo(arguments: &[&str]) -> Result {
	let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
	let status =
		Command::new(cargo).args(arguments).current_dir(workspace_root()).status()?;
	if !status.success() {
		return Err(format!("cargo {} failed", arguments.join(" ")).into());
	}
	Ok(())
}

fn workspace_root() -> PathBuf {
	Path::new(env!("CARGO_MANIFEST_DIR"))
		.parent()
		.expect("xtask is inside the workspace")
		.to_path_buf()
}
