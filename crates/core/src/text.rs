// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Turns the bytes of a text file into text. Many old subtitles and playlists don't say how they are
//! encoded.

use std::borrow::Cow;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_16BE, UTF_16LE};

pub fn decode(bytes: &[u8]) -> Cow<'_, str> {
    if Encoding::for_bom(bytes).is_none() {
        if let Some(encoding) = wide(bytes) {
            return encoding.decode(bytes).0;
        }
        if let Ok(text) = std::str::from_utf8(bytes) {
            return text.into();
        }
    }
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(bytes, true);
    // A mark at the start of the file still counts more than the guess.
    detector.guess(None, Utf8Detection::Allow).decode(bytes).0
}

/// Reads a letter written as `&name;` or `&#number;`, as in HTML and XML. Also returns its length.
pub fn entity(text: &str) -> Option<(char, usize)> {
    let end = text.bytes().take(12).position(|b| b == b';')?;
    let name = text[..end].strip_prefix('&')?;
    let letter = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "lrm" => '\u{200E}',
        "rlm" => '\u{200F}',
        _ => {
            let number = name.strip_prefix('#')?;
            let number = match number.strip_prefix(['x', 'X']) {
                Some(number) => u32::from_str_radix(number, 16),
                None => number.parse(),
            };
            char::from_u32(number.ok()?)?
        }
    };
    Some((letter, end + 1))
}

/// Finds text with two bytes for each letter that has no mark at its start. Digits, spaces and line
/// ends are everywhere in such files, and half of their bytes are zero.
fn wide(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = &bytes[..bytes.len().min(4096)];
    let zeros = |side: usize| {
        head.iter()
            .skip(side)
            .step_by(2)
            .filter(|b| **b == 0)
            .count()
    };
    let (first, second) = (zeros(0), zeros(1));
    let many = head.len() / 8;
    match () {
        _ if head.len() < 16 => None,
        _ if second > many && first < many / 4 => Some(UTF_16LE),
        _ if first > many && second < many / 4 => Some(UTF_16BE),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use encoding_rs::{EUC_KR, GBK, SHIFT_JIS, WINDOWS_1251, WINDOWS_1252};

    use super::*;

    const FRENCH: &str = "Où êtes-vous allés cet été ? À la plage, évidemment.";
    const RUSSIAN: &str = "Мы уходим, когда уходит прилив. Где ты был вчера вечером?";
    const JAPANESE: &str = "潮が引くとき、私たちは出発します。昨日の夜はどこにいましたか。";
    const CHINESE: &str = "潮水退去时我们就离开。昨天晚上你在哪里？我们一直在等你。";
    const KOREAN: &str = "썰물이 나갈 때 우리는 떠난다. 어젯밤에 어디 있었어?";

    #[test]
    fn guesses_old_encodings() {
        for (text, encoding) in [
            (FRENCH, WINDOWS_1252),
            (RUSSIAN, WINDOWS_1251),
            (JAPANESE, SHIFT_JIS),
            (CHINESE, GBK),
            (KOREAN, EUC_KR),
        ] {
            let (bytes, _, failed) = encoding.encode(text);
            assert!(!failed);
            assert_eq!(decode(&bytes), text, "{}", encoding.name());
        }
    }

    #[test]
    fn reads_unicode_with_and_without_a_mark() {
        for text in [FRENCH, RUSSIAN, JAPANESE] {
            // Subtitles always have times, too.
            let text = format!("1\r\n00:00:01,000 --> 00:00:02,000\r\n{text}\r\n");
            let marked = format!("\u{FEFF}{text}");
            assert_eq!(decode(text.as_bytes()), text);
            assert_eq!(decode(marked.as_bytes()), text);
            for swap in [u16::to_le_bytes, u16::to_be_bytes] {
                let bytes = |text: &str| text.encode_utf16().flat_map(swap).collect::<Vec<u8>>();
                assert_eq!(decode(&bytes(&text)), text);
                assert_eq!(decode(&bytes(&marked)), text);
            }
        }
    }
}
