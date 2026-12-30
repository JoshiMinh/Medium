// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Translations. The English text is the key. Each other language is one gettext file, which the
//! interface reads too, so there is one place to translate.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

static VIETNAMESE: AtomicBool = AtomicBool::new(false);

static WORDS: LazyLock<HashMap<String, String>> =
    LazyLock::new(|| read(include_str!("../../ui/lang/vi/LC_MESSAGES/medium-ui.po")));

/// Takes the chosen language, or without one that of the system, such as "vi-VN". What has no
/// translation is shown in English.
pub fn choose(chosen: Option<&str>, system: Option<&str>) {
    let is_vietnamese = chosen.or(system).is_some_and(|code| code.starts_with("vi"));
    VIETNAMESE.store(is_vietnamese, Ordering::Relaxed);
}

/// The language in use.
pub fn code() -> &'static str {
    match VIETNAMESE.load(Ordering::Relaxed) {
        true => "vi",
        false => "en",
    }
}

/// The text in the language in use.
pub fn tr(english: &str) -> &str {
    if !VIETNAMESE.load(Ordering::Relaxed) {
        return english;
    }
    WORDS.get(english).map_or(english, String::as_str)
}

/// The text in the language in use, with each `{}` replaced by the next value.
pub fn trf(english: &str, values: &[&dyn Display]) -> String {
    fill(tr(english), values)
}

fn fill(text: &str, values: &[&dyn Display]) -> String {
    let mut parts = text.split("{}");
    let mut filled = parts.next().unwrap_or_default().to_string();
    let mut values = values.iter();
    for part in parts {
        if let Some(value) = values.next() {
            filled += &value.to_string();
        }
        filled += part;
    }
    filled
}

/// Reads the entries of a gettext file that has each text on one line.
fn read(file: &str) -> HashMap<String, String> {
    let quoted = |line: &str| {
        let inner = line.trim().strip_prefix('"')?.strip_suffix('"')?;
        Some(inner.replace("\\\"", "\"").replace("\\n", "\n"))
    };
    let mut words = HashMap::new();
    let mut english = None;
    for line in file.lines() {
        if let Some(rest) = line.strip_prefix("msgid ") {
            english = quoted(rest).filter(|text| !text.is_empty());
        } else if let Some(rest) = line.strip_prefix("msgstr ")
            && let Some(english) = english.take()
            && let Some(other) = quoted(rest).filter(|text| !text.is_empty())
        {
            words.insert(english, other);
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_gettext_file() {
        let words = read("msgid \"\"\nmsgstr \"x\"\n\nmsgid \"Open file\"\nmsgstr \"Mở tệp\"\n");
        assert_eq!(words.len(), 1);
        assert_eq!(words["Open file"], "Mở tệp");
    }

    #[test]
    fn fills_the_places_in_order() {
        assert_eq!(fill("{} of {}", &[&1, &2]), "1 of 2");
        assert_eq!(fill("none", &[&1]), "none");
    }
}
