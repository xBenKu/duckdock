//! Embeds the manifest: layered child windows and per-monitor scaling need it.
fn main() {
    let m = format!("{}/assets/duckdock.manifest", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    println!("cargo:rerun-if-changed={m}");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{m}");
}
