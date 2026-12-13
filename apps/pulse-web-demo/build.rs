//! Compiles the native app's own panel (`apps/native/ui/panel.slint`, the
//! same file, not a copy, with its fonts and icons) and reads Pulse's
//! version from the root `Cargo.toml`. Only for wasm32: on other targets the
//! crate is empty.

fn main() {
    println!("cargo:rerun-if-changed=../native/ui");
    println!("cargo:rerun-if-changed=../native/fonts");
    println!("cargo:rerun-if-changed=../../docs/media/slint");
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return;
    }
    // Pulse's version (`[workspace.package]` in the root Cargo.toml), for
    // the About line in Settings and the update the demo offers.
    let root = std::fs::read_to_string("../../Cargo.toml").expect("the root Cargo.toml reads");
    let mut in_package = false;
    for line in root.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
        } else if in_package && let Some(v) = line.strip_prefix("version") {
            let v = v
                .trim_start()
                .trim_start_matches('=')
                .trim()
                .trim_matches('"');
            println!("cargo:rustc-env=PULSE_VERSION={v}");
        }
    }
    slint_build::compile("../native/ui/panel.slint").expect("compile ../native/ui/panel.slint");
}
