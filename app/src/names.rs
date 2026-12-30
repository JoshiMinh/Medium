// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Names for sound tracks and subtitles. The user's choice is remembered by name, because the next
//! file has them in other places.

use medium_core::languages;
use medium_media::StreamDetails;

/// Puts a language and further words together, such as "English (forced)".
pub fn describe(language: &str, details: &str) -> Option<String> {
    let language = languages::name(language);
    match (language, details) {
        (Some(language), details) if details.eq_ignore_ascii_case(language) => {
            Some(language.into())
        }
        (Some(language), "") => Some(language.into()),
        (Some(language), details) => Some(format!("{language} ({details})")),
        (None, "") => None,
        (None, details) => Some(details.into()),
    }
}

/// The name of one of several streams. The number counts them from 0.
pub fn of_stream(stream: &StreamDetails, number: usize) -> String {
    let number = || format!("Track {}", number + 1);
    describe(&stream.language, stream.title.trim()).unwrap_or_else(number)
}

/// Adds a number if the name is taken.
pub fn unique(name: String, is_taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|number| format!("{name} {number}"));
    let mut names = std::iter::once(name.clone()).chain(numbered);
    names.find(|name| !is_taken(name)).expect("endless")
}

/// The names of all sound tracks of a file.
pub fn of_streams(streams: &[StreamDetails]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (i, stream) in streams.iter().enumerate() {
        let name = of_stream(stream, i);
        names.push(unique(name, |name| names.iter().any(|n| n == name)));
    }
    names
}

/// Which of some names is best for a language: the language alone, or else with something added,
/// such as "English (SDH)".
pub fn best_in<'a>(language: &str, names: impl Iterator<Item = &'a str> + Clone) -> Option<usize> {
    let has_it = |name: &str| {
        let rest = name.strip_prefix(language);
        rest.is_some_and(|rest| rest.starts_with(' '))
    };
    let alone = names.clone().position(|name| name == language);
    alone.or_else(|| names.clone().position(has_it))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_best_name_for_a_language() {
        let names = ["English (SDH)", "German (forced)", "English", "Germanic"];
        let best = |language| best_in(language, names.into_iter());
        assert_eq!(best("English"), Some(2));
        assert_eq!(best("German"), Some(1));
        assert_eq!(best("French"), None);
    }

    #[test]
    fn every_stream_has_its_own_name() {
        let streams = [("eng", ""), ("eng", "Commentary"), ("", ""), ("eng", "")];
        let details = |(index, (language, title)): (usize, (&str, &str))| StreamDetails {
            index,
            language: language.into(),
            title: title.into(),
            is_wanted: false,
        };
        let streams: Vec<_> = streams.into_iter().enumerate().map(details).collect();
        let expected = ["English", "English (Commentary)", "Track 3", "English 2"];
        assert_eq!(of_streams(&streams), expected);
    }
}
