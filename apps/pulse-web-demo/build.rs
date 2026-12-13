//! Compiles the native app's own `panel.slint` (the same file, not a copy).
//! Only for wasm32: on other targets the crate is empty.

fn main() {
    println!("cargo:rerun-if-changed=../native/ui");
    println!("cargo:rerun-if-changed=../native/fonts");
    println!("cargo:rerun-if-changed=../../docs/media/slint");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        slint_build::compile("../native/ui/panel.slint").expect("compile ../native/ui/panel.slint");
    }
}
