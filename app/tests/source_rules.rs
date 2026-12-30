// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Rules from the plan that the compiler can't check.

use std::fs;
use std::path::{Path, PathBuf};

/// Where code may depend on the operating system.
const OS_CODE: &[&str] = &[
    "crates/platform/",
    // A DLL for Windows Explorer, empty on other systems.
    "crates/thumbnails/",
    "crates/media/src/gpu/",
    "crates/render/src/gpu/",
    "tools/bench/src/process.rs",
];

const COPYRIGHT: &str = "// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only";

fn sources() -> Vec<(String, String)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for folder in ["app", "crates", "tools"] {
        collect(&root, &root.join(folder), &mut found);
    }
    assert!(found.len() >= 10, "looked in the wrong place");
    found
}

fn collect(root: &Path, folder: &Path, found: &mut Vec<(String, String)>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for path in entries.map(|entry| entry.unwrap().path()) {
        if path.is_dir() {
            collect(root, &path, found);
        } else if path.extension().is_some_and(|e| e == "rs" || e == "slint") {
            let name = path.strip_prefix(root).unwrap().to_string_lossy();
            let text = fs::read_to_string(&path).unwrap();
            found.push((name.replace('\\', "/"), text));
        }
    }
}

#[test]
fn every_source_file_has_the_copyright_line() {
    for (name, text) in sources() {
        assert_eq!(text.lines().next(), Some(COPYRIGHT), "{name}");
    }
}

#[test]
fn only_named_places_depend_on_the_operating_system() {
    let marks = [
        "target_os",
        "target_family",
        "std::os::",
        "winit::platform::",
    ];
    for (name, text) in sources() {
        if name.ends_with("source_rules.rs") || OS_CODE.iter().any(|at| name.starts_with(at)) {
            continue;
        }
        for (number, line) in text.lines().enumerate() {
            let short =
                line.contains("cfg") && (line.contains("windows)") || line.contains("unix)"));
            let used = short || marks.iter().any(|mark| line.contains(mark));
            assert!(!used, "{name}:{}: {line}", number + 1);
        }
    }
}
