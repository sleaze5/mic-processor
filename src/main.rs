#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod chain_editor;
mod native_window;
mod shortcut_hook;
mod startup;
mod tray;
mod ui;

fn main() {
	mic_processor::logging::log_panics();
	if !tray::open_running_instance() {
		ui::run();
	}
}
