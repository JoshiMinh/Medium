// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! New names for files. The rules are those of Windows everywhere, so a renamed file can be copied
//! to any computer.

use std::ffi::OsStr;
use std::path::Path;

/// The file name from what the user typed. The file keeps its extension, which they need not type.
pub fn new_name(typed: &str, old: &Path) -> Result<String, &'static str> {
    let extension = old.extension().and_then(OsStr::to_str);
    let mut stem = typed.trim();
    if let Some(extension) = extension {
        let dot = stem.len().checked_sub(extension.len() + 1);
        if let Some((start, end)) = dot.and_then(|dot| stem.split_at_checked(dot))
            && end.starts_with('.')
            && end[1..].eq_ignore_ascii_case(extension)
        {
            stem = start;
        }
    }
    if stem.is_empty() || stem.chars().all(|c| c == '.') {
        return Err("Type a name");
    }
    if stem
        .chars()
        .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return Err(r#"A name can't contain < > : " / \ | ? *"#);
    }
    // Windows takes these for devices, with any extension.
    let first = stem.split('.').next().unwrap_or_default().trim_end();
    let is_device = ["con", "prn", "aux", "nul"]
        .iter()
        .any(|device| first.eq_ignore_ascii_case(device))
        || first.split_at_checked(3).is_some_and(|(port, number)| {
            (port.eq_ignore_ascii_case("com") || port.eq_ignore_ascii_case("lpt"))
                && number.len() == 1
                && number.starts_with(|c: char| c.is_ascii_digit())
        });
    if is_device {
        return Err("Windows keeps this name for itself");
    }
    let name = match extension {
        Some(extension) => format!("{stem}.{extension}"),
        None => stem.into(),
    };
    if name.ends_with('.') {
        return Err("A name can't end with a dot");
    }
    Ok(name)
}

/// Whether a pattern such as `{name} ({n})` makes usable names.
pub fn check_pattern(pattern: &str) -> Result<(), &'static str> {
    let example = pattern.replace("{name}", "x").replace("{n}", "1");
    new_name(&example, Path::new("x")).map(drop)
}

/// The name without extension that a pattern gives the file with this number out of `count`.
/// `{name}` stands for the name of the file and `{n}` for the number.
pub fn from_pattern(pattern: &str, input: &Path, number: usize, count: usize) -> String {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    // All numbers are as long as the last, so that the files stay in order.
    let width = count.to_string().len();
    // The name goes in last, because it may hold `{n}` itself.
    let parts = pattern.trim().split("{name}");
    let numbered: Vec<String> = parts
        .map(|part| part.replace("{n}", &format!("{number:0width$}")))
        .collect();
    numbered.join(&stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_names_each_file() {
        let input = Path::new("x/a{n}.jpg");
        assert_eq!(from_pattern("{name}", input, 3, 100), "a{n}");
        assert_eq!(
            from_pattern("Trip {n} {name}", input, 3, 100),
            "Trip 003 a{n}"
        );
        assert!(check_pattern("{name} ({n})").is_ok());
        for bad in ["", "a/b", "{other}?"] {
            assert!(check_pattern(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn keeps_the_extension() {
        let old = Path::new("folder/IMG_1.JPG");
        for typed in ["Cat", " Cat ", "Cat.jpg", "Cat.JPG"] {
            assert_eq!(new_name(typed, old).as_deref(), Ok("Cat.JPG"), "{typed}");
        }
        assert_eq!(new_name("v1.2", old).as_deref(), Ok("v1.2.JPG"));
        assert_eq!(new_name("é.png", old).as_deref(), Ok("é.png.JPG"));
        assert_eq!(new_name("Notes", Path::new("x")).as_deref(), Ok("Notes"));
    }

    #[test]
    fn refuses_what_is_no_name() {
        let old = Path::new("a.mp4");
        for typed in [
            "", " ", ".mp4", "..", "a/b", r"..\b", "a:b", "what?", "CON", "com1", "nul.x",
        ] {
            assert!(new_name(typed, old).is_err(), "{typed}");
        }
        assert!(new_name("end.", Path::new("x")).is_err());
        assert!(new_name("common", old).is_ok());
    }
}
