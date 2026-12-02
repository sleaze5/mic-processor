#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod chain_editor;
mod ui;

fn main() {
	ui::run();
}
