// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Puts the icon and version details inside the Windows program, and makes it load FFmpeg only
//! when a video or sound is opened.

use medium_core::PRODUCT_NAME;

fn main() {
    let icon = "../assets/medium.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    load_ffmpeg_late();
    winresource::WindowsResource::new()
        .set_icon(icon)
        .set("ProductName", PRODUCT_NAME)
        .set("FileDescription", PRODUCT_NAME)
        .set("CompanyName", "StackBase, Inc.")
        .set(
            "LegalCopyright",
            "Copyright © 2026 StackBase Inc. GPL-3.0-only.",
        )
        .compile_for("medium")
        .expect("embed the icon");
}

/// The names come from the build script of `medium-media`.
fn load_ffmpeg_late() {
    let Ok(names) = std::env::var("DEP_FFMPEG_DLLS") else {
        return;
    };
    for name in names.split(',') {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{name}");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
}
