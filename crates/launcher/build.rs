// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Gives `medium.com` the icon and the name of the program. Without them Task Manager shows the
//! file name.

use medium_core::PRODUCT_NAME;

fn main() {
    let icon = "../../assets/medium.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon(icon)
        .set("ProductName", PRODUCT_NAME)
        .set("FileDescription", PRODUCT_NAME)
        .set("CompanyName", "StackBase, Inc.")
        .set(
            "LegalCopyright",
            "Copyright © 2026 StackBase Inc. GPL-3.0-only.",
        )
        .compile()
        .expect("embed the name");
}
