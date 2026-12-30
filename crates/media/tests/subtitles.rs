// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Reads the subtitles inside videos and those of discs.

use std::path::Path;

use medium_media::{Input, SubtitleReader};
use medium_subtitles::{Content, Cues, Image};
use test_media::subtitles::{
    BOX, WITH_SUBTITLES, drawn_file, dvd_files, font, styled_file, with_subtitles,
};

/// Reads on to the end of the file.
fn finish(reader: &mut SubtitleReader) -> Cues {
    let mut cues = Cues::default();
    while let Some(progress) = reader.read().unwrap() {
        if progress.ends_open {
            cues.end_open(progress.time);
        }
        progress.cues.into_iter().for_each(|cue| cues.add(cue));
    }
    cues
}

fn read(path: &Path, index: usize, is_alone: bool) -> Cues {
    finish(&mut SubtitleReader::open(path, index, is_alone).unwrap())
}

fn text_at(cues: &Cues, time: f64) -> String {
    let texts = cues.at(time).into_iter().map(|content| match &*content {
        Content::Text(text) => text.plain(),
        Content::Image(_) => "a drawing".into(),
    });
    texts.collect::<Vec<_>>().join("|")
}

#[test]
fn finds_the_texts_of_every_container() {
    for recipe in &WITH_SUBTITLES {
        let path = with_subtitles(recipe).unwrap();
        let streams = Input::open(&path).unwrap().subtitles();
        assert!(!streams.is_empty(), "{}", recipe.name);
        for stream in streams {
            let cues = read(&path, stream.index, false);
            let is_drawn = recipe.arguments.contains("-map 2");
            let (first, second) = match is_drawn {
                true => ("a drawing", "a drawing"),
                false => ("We leave", "when the tide does."),
            };
            for (time, text) in [
                (0.9, ""),
                (1.1, first),
                (1.7, first),
                (2.1, second),
                (2.9, second),
            ] {
                assert_eq!(text_at(&cues, time), text, "{} at {time}", recipe.name);
            }
            // The encoders for television and DVDs don't write the end.
            let is_exact = !recipe.name.ends_with(".ts") && stream.index != 3;
            if is_exact {
                assert_eq!(text_at(&cues, 1.9), "", "{}", recipe.name);
                assert_eq!(text_at(&cues, 3.1), "", "{}", recipe.name);
            }
        }
    }
}

#[test]
fn knows_names_and_what_the_file_wants() {
    let of = |i: usize| {
        let input = Input::open(&with_subtitles(&WITH_SUBTITLES[i]).unwrap()).unwrap();
        let streams = input.subtitles().into_iter();
        let all = streams.map(|s| (s.language, s.title, s.is_wanted));
        all.collect::<Vec<_>>()
    };
    let expected = [
        ("eng".into(), String::new(), false),
        ("ger".into(), "Full".into(), false),
    ];
    assert_eq!(of(0), expected);
    assert_eq!(of(1), [("eng".into(), String::new(), true)]);
}

#[test]
fn a_jump_finds_what_is_already_visible() {
    for recipe in &WITH_SUBTITLES {
        let path = with_subtitles(recipe).unwrap();
        let index = Input::open(&path).unwrap().subtitles()[0].index;
        let mut reader = SubtitleReader::open(&path, index, false).unwrap();
        finish(&mut reader);
        // For television, ffmpeg makes one that lasts from the first to the end of the second.
        let from = if recipe.name.ends_with(".ts") {
            0.95
        } else {
            1.95
        };
        reader.seek(from).unwrap();
        let cues = finish(&mut reader);
        assert_ne!(text_at(&cues, 2.5), "", "{}", recipe.name);
        reader.seek(0.0).unwrap();
        assert_ne!(text_at(&finish(&mut reader), 1.5), "", "{}", recipe.name);
    }
}

#[test]
fn styled_subtitles_keep_everything() {
    let path = styled_file().unwrap();
    let index = Input::open(&path).unwrap().subtitles()[0].index;
    let mut reader = SubtitleReader::open(&path, index, false).unwrap();
    assert!(reader.script().unwrap().contains("PlayResX: 320"));
    let fonts: Vec<_> = reader
        .fonts()
        .iter()
        .map(|(_, data)| data.to_vec())
        .collect();
    assert_eq!(fonts, Vec::from_iter(font()));
    let mut events = Vec::new();
    while let Some(progress) = reader.read().unwrap() {
        events.extend(progress.events);
    }
    let times: Vec<_> = events
        .iter()
        .map(|event| (event.start, event.end))
        .collect();
    assert_eq!(times, [(1.0, 1.8), (2.0, 3.0)]);
    let start = r"0,0,Default,,0,0,0,,{\an7\pos(60,40)";
    assert!(events[0].text.starts_with(start), "{}", events[0].text);

    // FFmpeg makes up styles for all other texts.
    let path = with_subtitles(&WITH_SUBTITLES[1]).unwrap();
    let index = Input::open(&path).unwrap().subtitles()[0].index;
    let reader = SubtitleReader::open(&path, index, false).unwrap();
    assert_eq!(reader.script(), None);
}

#[test]
fn reads_the_files_of_discs() {
    for path in [drawn_file().unwrap(), dvd_files().unwrap()] {
        let streams = Input::open(&path).unwrap().subtitles();
        assert_eq!(streams.len(), 1, "{path:?}");
        let cues = read(&path, streams[0].index, true);
        assert_eq!(text_at(&cues, 0.9), "", "{path:?}");
        let found = cues.at(1.1);
        let [Content::Image(image)] = &found.iter().map(|c| &**c).collect::<Vec<_>>()[..] else {
            panic!("{found:?}");
        };
        check(image);
        // DVDs don't say when it ends.
        if path.extension().is_some_and(|e| e == "sup") {
            assert_eq!(text_at(&cues, 1.9), "");
        }
        assert_eq!(text_at(&cues, 2.1), "a drawing", "{path:?}");
    }
}

/// It must be the red box of `drawn`. DVDs store it roughly.
fn check(image: &Image) {
    let [x, y, width, height] = BOX;
    assert_eq!(image.canvas, (320, 180));
    for (found, wanted) in [
        (image.x, x),
        (image.y, y),
        (image.width, width),
        (image.height, height),
    ] {
        assert!(found.abs_diff(wanted) <= 2, "{found} instead of {wanted}");
    }
    assert_eq!(image.pixels.len(), (image.width * image.height) as usize);
    let middle = image.width * (image.height / 2) + image.width / 2;
    let [red, green, blue, opacity] = image.palette[image.pixels[middle as usize] as usize];
    assert!(red > 200 && green < 60 && blue < 60 && opacity > 200);
}
