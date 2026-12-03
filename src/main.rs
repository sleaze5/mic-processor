#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod chain_editor;
mod startup;
mod tray;
mod ui;

fn main() {
	if !tray::open_running_instance() {
		ui::run();
	}
}
