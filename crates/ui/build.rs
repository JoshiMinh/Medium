// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

fn main() {
    // One file for each language, which the Rust code reads too. So no text has a context.
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/main.slint", config).expect("compile the interface");
}
