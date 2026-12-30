// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! SAMI files (smi), the format of old Windows Media Players. Still common in Korea.

use crate::markup::{attribute, html};
use crate::{Content, Cue};

/// How long the last text stays if nothing ends it, in seconds.
const LAST: f64 = 5.0;

pub fn read(text: &str) -> Vec<Cue> {
    // Only ASCII letters change, so positions stay the same.
    let lower = text.to_ascii_lowercase();
    let starts: Vec<usize> = lower.match_indices("<sync").map(|(at, _)| at).collect();
    let mut cues: Vec<Cue> = Vec::new();
    // A file can hold several languages. The first one counts.
    let mut language = None;
    for (i, start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(text.len());
        let part = &text[*start..end];
        let Some((tag, body)) = part.split_once('>') else {
            continue;
        };
        let Some(time) = attribute(tag, "start").and_then(|time| time.parse::<f64>().ok()) else {
            continue;
        };
        let time = time / 1000.0;
        let paragraph = body.trim_start();
        let is_paragraph = paragraph
            .get(..2)
            .is_some_and(|p| p.eq_ignore_ascii_case("<p"));
        let class = paragraph.split('>').next().filter(|_| is_paragraph);
        let class = class.and_then(|tag| attribute(tag, "class"));
        let class = class.unwrap_or_default().to_ascii_lowercase();
        if *language.get_or_insert_with(|| class.clone()) != class {
            continue;
        }
        if let Some(last) = cues.last_mut().filter(|cue| cue.end.is_infinite()) {
            last.end = time;
        }
        let text = body.split("</BODY").next().unwrap_or_default();
        let text = text.split("</body").next().unwrap_or_default();
        // Only `<br>` ends a line.
        let text = html(&text.replace(['\r', '\n'], " "));
        if !text.spans.is_empty() {
            cues.push(Cue::new(time, f64::INFINITY, Content::Text(text)));
        }
    }
    if let Some(last) = cues.last_mut().filter(|cue| cue.end.is_infinite()) {
        last.end = last.start + LAST;
    }
    cues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_first_language() {
        let file = "<SAMI><BODY><sync start=\"1000\"><p class=KRCC>안녕\n<br>하세요<P Class=x>\
                    <SYNC Start=1000><P Class=ENCC>Hello<SYNC Start=2000><P Class=ENCC>&nbsp;\
                    <SYNC Start=3000><P Class=KRCC>끝</BODY></SAMI>";
        let cues = read(file);
        let found: Vec<_> = cues.iter().map(|cue| (cue.start, cue.end)).collect();
        assert_eq!(found, [(1.0, 3.0), (3.0, 8.0)]);
        let Content::Text(text) = &*cues[0].content else {
            panic!("{cues:?}");
        };
        assert_eq!(text.plain(), "안녕\n하세요");
    }
}
