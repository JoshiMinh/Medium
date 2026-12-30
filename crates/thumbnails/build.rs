// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Puts the version details inside the thumbnail library.

use medium_core::PRODUCT_NAME;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set("ProductName", PRODUCT_NAME)
        .set("FileDescription", "Medium thumbnails")
        .set("CompanyName", "StackBase, Inc.")
        .set(
            "LegalCopyright",
            "Copyright © 2026 StackBase Inc. GPL-3.0-only.",
        )
        .compile()
        .expect("embed the version");
}
