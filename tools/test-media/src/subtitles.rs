// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Makes subtitles, and videos that contain them.

use std::fs;
use std::path::PathBuf;

use crate::{Recipe, SEEKING, make, media, recipe};

/// Two subtitles that fit the videos of `SEEKING`.
pub const SRT: &str = "1\n00:00:01,000 --> 00:00:01,800\nWe leave\n\n\
                       2\n00:00:02,000 --> 00:00:03,000\nwhen the <i>tide</i> does.\n";

/// Videos of four seconds. The second input holds `SRT` and the third one `drawn()`.
pub const WITH_SUBTITLES: [Recipe; 6] = [
    recipe(
        "subtitles-text.mkv",
        "-map 0 -map 1 -map 1 -c copy -c:s:0 srt -c:s:1 ass \
         -metadata:s:s:0 language=eng -metadata:s:s:1 language=ger -metadata:s:s:1 title=Full \
         -disposition:s:0 0 -disposition:s:1 0",
    ),
    recipe(
        "subtitles-wanted.mkv",
        "-map 0 -map 1 -c copy -c:s srt -metadata:s:s:0 language=eng -disposition:s:0 default",
    ),
    recipe(
        "subtitles-text.mp4",
        "-map 0 -map 1 -c copy -c:s mov_text -metadata:s:s:0 language=eng",
    ),
    recipe(
        "subtitles-disc.mkv",
        "-map 0 -map 2 -map 2 -c copy -c:s:1 dvdsub",
    ),
    recipe(
        "subtitles-television.ts",
        "-map 0 -map 2 -c copy -c:s dvbsub",
    ),
    recipe(
        "subtitles-web.mkv",
        "-map 0 -map 1 -c copy -c:s webvtt -metadata:s:s:0 language=jpn",
    ),
];

/// Where the box that `drawn` draws is: left, top, width and height. The picture is 320 by 180.
pub const BOX: [u32; 4] = [60, 130, 200, 30];

/// Drawn subtitles as on Blu-ray discs: a red box instead of each text of `SRT`.
pub fn drawn() -> Vec<u8> {
    let [x, y, width, height] = BOX.map(|n| (n as u16).to_be_bytes());
    let size = [320u16, 180].map(u16::to_be_bytes).concat();
    // For each row, a run of pixels with colour 1, and an end.
    let row = [0, 0x80 | 0x40, BOX[2] as u8, 1, 0, 0];
    let pixels = row.repeat(BOX[3] as usize);
    let mut file = Vec::new();
    let mut number = 0u16;
    let mut show = |time: f64, is_visible: bool| {
        let mut add = |kind: u8, data: &[u8]| {
            file.extend(b"PG");
            file.extend(((time * 90_000.0) as u32).to_be_bytes());
            file.extend([0; 4]);
            file.push(kind);
            file.extend((data.len() as u16).to_be_bytes());
            file.extend(data);
        };
        // What the picture consists of from now on.
        let mut parts = size.clone();
        parts.push(0x10);
        parts.extend(number.to_be_bytes());
        parts.extend([
            if is_visible { 0x80 } else { 0 },
            0,
            0,
            u8::from(is_visible),
        ]);
        if is_visible {
            parts.extend([[0, 0, 0, 0], [x[0], x[1], y[0], y[1]]].concat());
        }
        add(0x16, &parts);
        add(0x17, &[&[1, 0][..], &x, &y, &width, &height].concat());
        if is_visible {
            // Colour 1 is red and opaque: brightness, red, blue, opacity.
            add(0x14, &[0, 0, 1, 81, 240, 90, 255]);
            let length = (pixels.len() as u32 + 4).to_be_bytes();
            let head = [&[0, 0, 0, 0xC0][..], &length[1..], &width, &height].concat();
            add(0x15, &[head, pixels.clone()].concat());
        }
        add(0x80, &[]);
        number += 1;
    };
    // Without something at the start, ffmpeg would shift the times.
    show(0.0, false);
    for (time, is_visible) in [(1.0, true), (1.8, false), (2.0, true), (3.0, false)] {
        show(time, is_visible);
    }
    file
}

/// Styled subtitles for a picture of 320 by 180: first a red box at `STYLED_BOX`, then a green one
/// that moves to the right the whole time.
pub const STYLED: &str = "\
[Script Info]
ScriptType: v4.00+
PlayResX: 320
PlayResY: 180

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, \
Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, \
Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,20,&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,\
0,0,0,0,100,100,0,0,1,0,0,2,10,10,10,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:01.80,Default,,0,0,0,,\
{\\an7\\pos(60,40)\\1c&H0000FF&\\p1}m 0 0 l 100 0 100 20 0 20
Dialogue: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,\
{\\an7\\move(20,100,220,100)\\1c&H00FF00&\\p1}m 0 0 l 50 0 50 20 0 20
";

/// Left, top, width and height of the first box of `STYLED`.
pub const STYLED_BOX: [u32; 4] = [60, 40, 100, 20];

/// The name of the font that `font` returns. No system has one of that name.
pub const FONT: &str = "Qmpact";

/// A font for tests that is much narrower than others, or nothing if this system has none. It is
/// the Impact of the system with another name.
pub fn font() -> Option<Vec<u8>> {
    let places = [
        "C:/Windows/Fonts/impact.ttf",
        "/System/Library/Fonts/Supplemental/Impact.ttf",
        "/usr/share/fonts/truetype/msttcorefonts/Impact.ttf",
    ];
    let mut font = places.iter().find_map(|place| fs::read(place).ok())?;
    // Names are stored with one or two bytes for each letter.
    let wide = |name: &str| name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let names: [(Vec<u8>, Vec<u8>); 2] =
        [("Impact".into(), FONT.into()), (wide("Impact"), wide(FONT))];
    for (old, new) in names {
        let places = font.windows(old.len()).enumerate();
        let places = places.filter(|(_, bytes)| *bytes == old).map(|(at, _)| at);
        for at in places.collect::<Vec<_>>() {
            font[at..at + new.len()].copy_from_slice(&new);
        }
    }
    Some(font)
}

/// A video of four seconds with `STYLED`, and with `font` if there is one.
pub fn styled_file() -> Result<PathBuf, String> {
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let video = text(SEEKING[0].file()?);
    let styled = text(write("styled.ass", STYLED.as_bytes())?);
    let font = font().map(|font| write("font.ttf", &font)).transpose()?;
    let mut arguments = vec!["-i", &video, "-i", &styled];
    arguments.extend("-map 0 -map 1 -c copy -disposition:s:0 default".split_whitespace());
    let font = font.map(text);
    if let Some(font) = &font {
        let kind = "mimetype=application/x-truetype-font";
        arguments.extend(["-attach", font, "-metadata:s:t:0", kind]);
    }
    make("subtitles-styled.mkv", arguments)
}

/// Writes a file into the folder with all test files.
fn write(name: &str, data: &[u8]) -> Result<PathBuf, String> {
    let path = media().join(name);
    if !fs::read(&path).is_ok_and(|old| old == data) {
        fs::create_dir_all(media()).map_err(|e| e.to_string())?;
        // Tests run at the same time, and none may see half a file.
        let id = format!("{}-{:?}", std::process::id(), std::thread::current().id());
        let unfinished = media().join(format!("unfinished-{id}-{name}"));
        fs::write(&unfinished, data).map_err(|e| e.to_string())?;
        fs::rename(&unfinished, &path).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

/// The file with the subtitles of `drawn`.
pub fn drawn_file() -> Result<PathBuf, String> {
    write("subtitles.sup", &drawn())
}

/// One of `WITH_SUBTITLES`.
pub fn with_subtitles(recipe: &Recipe) -> Result<PathBuf, String> {
    let text = write("subtitles.srt", SRT.as_bytes())?;
    let inputs = [SEEKING[0].file()?, text, drawn_file()?];
    let inputs = inputs.map(|path| path.to_string_lossy().into_owned());
    let inputs = inputs.iter().flat_map(|path| ["-i", path.as_str()]);
    make(
        recipe.name,
        inputs.chain(recipe.arguments.split_whitespace()),
    )
}

/// The subtitles of `drawn` as on DVDs: two files, of which this returns the one to open.
pub fn dvd_files() -> Result<PathBuf, String> {
    let source = drawn_file()?.to_string_lossy().into_owned();
    let options = "-map 0 -c:s dvdsub -f vob".split_whitespace();
    let made = make(
        "subtitles-dvd.sub",
        ["-i", &source].into_iter().chain(options),
    )?;
    let data = fs::read(&made).map_err(|e| e.to_string())?;
    // Each subtitle starts with the header of a pack, followed by private data.
    let starts = |code: &'static [u8]| {
        let at = data.windows(4).enumerate();
        at.filter(move |(_, bytes)| *bytes == code)
            .map(|(at, _)| at)
    };
    let mut places = starts(b"\0\0\x01\xBD").map(|at| {
        let pack = starts(b"\0\0\x01\xBA").take_while(|pack| *pack < at).last();
        pack.unwrap_or(0)
    });
    let mut index = String::from(
        "# VobSub index file, v7 (do not modify this line!)\nsize: 320x180\n\
         palette: 000000, 0000ff, 00ff00, ff0000, ffff00, ff00ff, 00ffff, ffffff, \
         808080, 800000, 008000, 000080, 808000, 800080, 008080, c0c0c0\n\
         id: fr, index: 0\n",
    );
    for time in ["00:00:01:000", "00:00:02:000"] {
        let place = places.next().ok_or("ffmpeg made no DVD subtitles")?;
        index += &format!("timestamp: {time}, filepos: {place:09x}\n");
    }
    write("subtitles-dvd.idx", index.as_bytes())
}
