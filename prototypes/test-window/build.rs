// Copyright © 2026 StackBase Inc. All rights reserved.
//
// Puts the app icon inside every program that opens a test window.

fn main() {
    let icon = "../../assets/medium.ico";
    println!("cargo:rerun-if-changed={icon}");
    winresource::WindowsResource::new()
        .set_icon(icon)
        .compile()
        .expect("embed the icon");
    // winresource only links the icon into this package's own programs. A native library is
    // passed on to every program that uses this crate.
    println!("cargo:rustc-link-search=native={}", std::env::var("OUT_DIR").unwrap());
    println!("cargo:rustc-link-lib=dylib:+verbatim=main_res.res");
}
