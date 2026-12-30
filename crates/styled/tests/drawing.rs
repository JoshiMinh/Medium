// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Draws styled subtitles with libass. Without the library, there is nothing to test.

use medium_styled::{Drawing, Script, View, problem};
use test_media::subtitles::{FONT, STYLED, STYLED_BOX, font};

const VIEW: View = View {
    size: (640, 360),
    video: (320, 180),
    letters: 1.0,
    raised: 0.0,
};

fn is_missing() -> bool {
    if let Some(problem) = problem() {
        println!("SKIPPED: {problem}");
    }
    problem().is_some()
}

/// The part of `STYLED` before its events.
fn header() -> &'static str {
    &STYLED[..STYLED.find("Dialogue:").unwrap()]
}

/// Draws one text that is always visible.
fn draw(text: &str, view: &View) -> Drawing {
    let mut script = Script::with_header(header(), &[]).unwrap();
    script.add(&format!("0,0,Default,,0,0,0,,{text}"), 0.0, 10.0);
    script.draw(1.0, view).unwrap().expect("something visible")
}

fn middle(drawing: &Drawing) -> &[u8] {
    let at = (drawing.height / 2 * drawing.width + drawing.width / 2) as usize * 4;
    &drawing.pixels[at..at + 4]
}

/// Left, top, width and height of what can be seen. libass leaves some room around it.
fn seen(drawing: &Drawing) -> [u32; 4] {
    let pixels = drawing.pixels.chunks(4).zip(0..);
    let places = pixels.filter(|(pixel, _)| pixel[3] > 60);
    let (across, down): (Vec<u32>, Vec<u32>) = places
        .map(|(_, at): (_, u32)| (at % drawing.width, at / drawing.width))
        .unzip();
    let range = |all: &[u32]| (*all.iter().min().unwrap(), *all.iter().max().unwrap());
    let ((left, right), (top, bottom)) = (range(&across), range(&down));
    [
        drawing.x + left,
        drawing.y + top,
        right - left + 1,
        bottom - top + 1,
    ]
}

fn assert_seen(drawing: &Drawing, wanted: [u32; 4]) {
    let found = seen(drawing);
    let is_near = found.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1);
    assert!(is_near, "{found:?} instead of {wanted:?}");
}

#[test]
fn a_file_is_drawn_as_it_says() {
    if is_missing() {
        return;
    }
    let mut script = Script::read(STYLED).unwrap();
    assert_eq!(script.draw(0.5, &VIEW), Some(None));
    assert_eq!(script.draw(0.6, &VIEW), None, "nothing changed");
    let first = script.draw(1.0, &VIEW).unwrap().unwrap();
    // The window is twice as large.
    assert_seen(&first, STYLED_BOX.map(|n| n * 2));
    assert_eq!(middle(&first), [255, 0, 0, 255]);
    assert_eq!(script.draw(1.79, &VIEW), None, "it stays the same");
    assert_eq!(script.draw(1.8, &VIEW), Some(None));
    // The second one moves.
    for (time, x) in [(2.0, 40), (2.5, 240), (2.75, 340)] {
        let drawing = script.draw(time, &VIEW).unwrap().unwrap();
        assert_seen(&drawing, [x, 200, 100, 40]);
        assert_eq!(middle(&drawing), [0, 255, 0, 255]);
    }
    // Another size of the window changes a text that stands still.
    script.draw(1.5, &VIEW);
    let small = View {
        size: (320, 180),
        ..VIEW
    };
    let drawing = script.draw(1.5, &small).unwrap().unwrap();
    assert_seen(&drawing, STYLED_BOX);
}

#[test]
fn events_can_come_one_by_one() {
    if is_missing() {
        return;
    }
    let mut script = Script::with_header(header(), &[]).unwrap();
    assert_eq!(script.draw(1.0, &VIEW), Some(None));
    // Half transparent, so drawing it twice would show.
    let event = r"0,0,Default,,0,0,0,,{\an7\pos(60,40)\1a&H80&\p1}m 0 0 l 100 0 100 20 0 20";
    script.add(event, 1.0, 2.0);
    let once = script.draw(1.5, &VIEW).unwrap().unwrap();
    assert_eq!(middle(&once), [127; 4]);
    script.add(event, 1.0, 2.0);
    assert_eq!(script.draw(1.5, &VIEW), None);
    assert!(script.bytes() > event.len());
    script.forget_before(1.9);
    assert!(script.bytes() > 0);
    script.clear();
    assert_eq!(script.bytes(), 0);
    assert_eq!(script.draw(1.5, &VIEW), Some(None));
    // After a jump back, the same event comes again.
    script.add(event, 1.0, 2.0);
    assert_eq!(script.draw(1.5, &VIEW), Some(Some(once)));
}

#[test]
fn letters_grow_and_texts_make_room() {
    if is_missing() {
        return;
    }
    let usual = draw("HHH", &VIEW);
    let large = View {
        letters: 2.0,
        ..VIEW
    };
    let height = |drawing: &Drawing| f64::from(seen(drawing)[3]);
    let ratio = height(&draw("HHH", &large)) / height(&usual);
    assert!((ratio - 2.0).abs() < 0.2, "{ratio}");

    let raised = View {
        raised: 0.25,
        ..VIEW
    };
    let bottom = |drawing: &Drawing| {
        let [_, top, _, height] = seen(drawing);
        top + height
    };
    let moved = bottom(&usual) - bottom(&draw("HHH", &raised));
    // A quarter of the height, or less if the margin of the text is a part of it.
    println!("moved up by {moved}");
    assert!((60..=90).contains(&moved), "{moved}");
    // What has an exact place stays there.
    let placed = r"{\an5\pos(160,150)}HHH";
    assert_eq!(draw(placed, &raised), draw(placed, &VIEW));
}

#[test]
fn files_bring_their_own_fonts() {
    let Some(font) = font().filter(|_| !is_missing()) else {
        println!("SKIPPED: no font to test with");
        return;
    };
    let width = |fonts: &[(String, &[u8])]| {
        let mut script = Script::with_header(header(), fonts).unwrap();
        let text = format!("0,0,Default,,0,0,0,,{{\\fn{FONT}}}WWWWWWWW");
        script.add(&text, 0.0, 10.0);
        seen(&script.draw(1.0, &VIEW).unwrap().unwrap())[2]
    };
    let (own, other) = (width(&[("font.ttf".into(), &font)]), width(&[]));
    println!("{own} instead of {other} pixels wide");
    assert!(own * 10 < other * 9);
    // Damaged ones do no harm.
    for end in [0, 1, 100, font.len() / 2] {
        width(&[("font.ttf".into(), &font[..end])]);
    }
}

/// libass itself is tested by others. This is about what we do with its results.
#[test]
fn damaged_files_do_no_harm() {
    if is_missing() {
        return;
    }
    let mut state = 1u64;
    let mut random = |most: usize| {
        // Numbers that are the same each time.
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (state >> 33) as usize % most
    };
    let small = View {
        size: (160, 90),
        ..VIEW
    };
    let parts = [
        "-1",
        "0",
        "9999999",
        "\\",
        "{",
        "}",
        ",",
        "\n",
        "\\t(",
        "\\fscx9999",
        "\\org(-9999,1)",
        "\\blur50",
        "\\p1",
        "m 0 0 l 9999999 1",
        "\0",
        "é",
    ];
    for _ in 0..300 {
        let mut text = STYLED.to_string();
        for _ in 0..=random(4) {
            let at = random(text.len());
            if text.is_char_boundary(at) {
                text.insert_str(at, parts[random(parts.len())]);
            }
        }
        if let Ok(mut script) = Script::read(&text) {
            for time in [-1.0, 1.5, 2.2, 1e300, f64::NAN] {
                if let Some(Some(drawing)) = script.draw(time, &small) {
                    assert!(drawing.x + drawing.width <= 160);
                    assert!(drawing.y + drawing.height <= 90);
                }
            }
        }
    }
    let empty = View {
        size: (0, 0),
        video: (0, 0),
        letters: 0.0,
        raised: f64::NAN,
    };
    let _ = Script::read(STYLED).unwrap().draw(1.5, &empty);
}
