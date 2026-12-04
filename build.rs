#[expect(dead_code, reason = "The version resource uses only part of the metadata.")]
#[path = "src/metadata.rs"]
mod metadata;

fn main() {
	println!("cargo:rerun-if-changed=src/metadata.rs");
	println!("cargo:rerun-if-changed=Cargo.toml");
	println!("cargo:rerun-if-changed=resources/icon.ico");
	println!("cargo:rerun-if-changed=resources/muted.ico");
	println!("cargo:rerun-if-changed=resources/mute_badge.ico");

	winresource::WindowsResource::new()
		.set_icon("resources/icon.ico")
		.set_icon_with_id("resources/muted.ico", "2")
		.set_icon_with_id("resources/mute_badge.ico", "3")
		.set("ProductName", metadata::DISPLAY_NAME)
		.set("FileDescription", metadata::DISPLAY_NAME)
		.set("InternalName", metadata::NAME)
		.set("OriginalFilename", "mic-processor.exe")
		.set("Comments", metadata::DESCRIPTION)
		.set("CompanyName", metadata::AUTHOR.display_name)
		.set("LegalCopyright", metadata::COPYRIGHT)
		.compile()
		.expect("could not embed the Windows version resource");
}
