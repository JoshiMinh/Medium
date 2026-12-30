// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Names for the codes that files use for languages.

/// The code with two letters, those with three, and the name. Some languages have two codes with
/// three letters.
#[rustfmt::skip]
const LANGUAGES: &[(&str, &[&str], &str)] = &[
    ("ar", &["ara"], "Arabic"),
    ("bg", &["bul"], "Bulgarian"),
    ("bn", &["ben"], "Bengali"),
    ("ca", &["cat"], "Catalan"),
    ("cs", &["cze", "ces"], "Czech"),
    ("da", &["dan"], "Danish"),
    ("de", &["ger", "deu"], "German"),
    ("el", &["gre", "ell"], "Greek"),
    ("en", &["eng"], "English"),
    ("es", &["spa"], "Spanish"),
    ("et", &["est"], "Estonian"),
    ("eu", &["baq", "eus"], "Basque"),
    ("fa", &["per", "fas"], "Persian"),
    ("fi", &["fin"], "Finnish"),
    ("fr", &["fre", "fra"], "French"),
    ("gl", &["glg"], "Galician"),
    ("he", &["heb"], "Hebrew"),
    ("hi", &["hin"], "Hindi"),
    ("hr", &["hrv"], "Croatian"),
    ("hu", &["hun"], "Hungarian"),
    ("id", &["ind"], "Indonesian"),
    ("is", &["ice", "isl"], "Icelandic"),
    ("it", &["ita"], "Italian"),
    ("ja", &["jpn"], "Japanese"),
    ("ko", &["kor"], "Korean"),
    ("lt", &["lit"], "Lithuanian"),
    ("lv", &["lav"], "Latvian"),
    ("ms", &["may", "msa"], "Malay"),
    ("nl", &["dut", "nld"], "Dutch"),
    ("no", &["nor", "nob"], "Norwegian"),
    ("pl", &["pol"], "Polish"),
    ("pt", &["por"], "Portuguese"),
    ("ro", &["rum", "ron"], "Romanian"),
    ("ru", &["rus"], "Russian"),
    ("sk", &["slo", "slk"], "Slovak"),
    ("sl", &["slv"], "Slovenian"),
    ("sr", &["srp"], "Serbian"),
    ("sv", &["swe"], "Swedish"),
    ("ta", &["tam"], "Tamil"),
    ("te", &["tel"], "Telugu"),
    ("th", &["tha"], "Thai"),
    ("tl", &["tgl", "fil"], "Filipino"),
    ("tr", &["tur"], "Turkish"),
    ("uk", &["ukr"], "Ukrainian"),
    ("ur", &["urd"], "Urdu"),
    ("vi", &["vie"], "Vietnamese"),
    ("zh", &["chi", "zho"], "Chinese"),
];

/// The name of a language, from a code such as `en`, `eng` or `en-GB`, or from the name itself.
pub fn name(code: &str) -> Option<&'static str> {
    let base = code.split(['-', '_']).next()?.to_lowercase();
    let is_it = |(two, three, name): &&(&str, &[&str], &str)| {
        *two == base || three.contains(&base.as_str()) || name.to_lowercase() == base
    };
    LANGUAGES.iter().find(is_it).map(|(_, _, name)| *name)
}

/// The code with two letters and the name of every language.
pub fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    LANGUAGES.iter().map(|(code, _, name)| (*code, *name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_names() {
        for code in ["de", "ger", "DEU", "de-AT", "German"] {
            assert_eq!(name(code), Some("German"), "{code}");
        }
        for unknown in ["", "und", "forced", "2024"] {
            assert_eq!(name(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn every_code_belongs_to_one_language() {
        let codes = |(two, three, _): &(&'static str, &'static [&'static str], _)| {
            [*two].into_iter().chain(three.iter().copied())
        };
        let mut all: Vec<_> = LANGUAGES.iter().flat_map(codes).collect();
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count);
    }
}
