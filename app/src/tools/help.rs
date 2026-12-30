// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What `medium help` says.

use medium_core::PRODUCT_NAME;

/// A tool: its name, what it does, how it is written and examples.
pub struct Entry {
    pub name: &'static str,
    what: &'static str,
    pub usage: &'static str,
    examples: &'static [&'static str],
}

const fn entry(
    name: &'static str,
    what: &'static str,
    usage: &'static str,
    examples: &'static [&'static str],
) -> Entry {
    Entry {
        name,
        what,
        usage,
        examples,
    }
}

pub const TOOLS: &[Entry] = &[
    entry(
        "info",
        "Say what a file is made of",
        "info FILE [--json]",
        &["info film.mkv", "info photo.jpg --json"],
    ),
    entry(
        "convert",
        "Save a picture, video or sound in another format",
        "convert FILE -o NEW [--quality 1..100] [--max N] [--from TIME] [--to TIME]",
        &[
            "convert photo.png -o photo.jpg --quality 85",
            "convert film.mkv -o small.mp4 --max 720 --quality 40",
            "convert film.mp4 --from 1:00 --to 1:05 -o moment.gif",
            "convert *.png --to-format jpg --out-dir converted",
        ],
    ),
    entry(
        "crop",
        "Cut a picture to a part of it",
        "crop FILE (--rect X,Y,WIDTH,HEIGHT | --ratio 16:9) -o NEW",
        &["crop photo.jpg --ratio 16:9 -o wide.jpg"],
    ),
    entry(
        "resize",
        "Change the size of a picture",
        "resize FILE (--width N | --height N | --max N) -o NEW",
        &[
            "resize photo.jpg --max 1600 -o small.jpg",
            "resize *.jpg --max 1600 --out-dir small",
        ],
    ),
    entry(
        "adjust",
        "Change brightness, contrast and saturation, each from -100 to 100",
        "adjust FILE [--brightness N] [--contrast N] [--saturation N] -o NEW",
        &["adjust photo.jpg --brightness 10 --saturation -20 -o soft.jpg"],
    ),
    entry(
        "rotate",
        "Turn a picture to the right",
        "rotate FILE 90|180|270 -o NEW",
        &["rotate photo.jpg 90 -o turned.jpg"],
    ),
    entry(
        "flip",
        "Mirror a picture",
        "flip FILE horizontal|vertical -o NEW",
        &["flip photo.jpg horizontal -o mirrored.jpg"],
    ),
    entry(
        "cut",
        "Copy a part of a video or song, without encoding it again",
        "cut FILE [--from TIME] [--to TIME] -o NEW",
        &["cut film.mp4 --from 1:00 --to 2:30 -o part.mp4"],
    ),
    entry(
        "extract-audio",
        "Copy the sound of a video",
        "extract-audio FILE -o NEW",
        &["extract-audio film.mp4 -o sound.m4a"],
    ),
    entry(
        "remove-audio",
        "Copy a video without its sound",
        "remove-audio FILE -o NEW",
        &["remove-audio film.mp4 -o silent.mp4"],
    ),
];

pub fn find(name: &str) -> Option<&'static Entry> {
    TOOLS.iter().find(|entry| entry.name == name)
}

pub fn version() -> String {
    format!("{PRODUCT_NAME} {}", env!("CARGO_PKG_VERSION"))
}

/// The help about one tool, or the list of them.
pub fn text(tool: Option<&str>) -> Result<String, String> {
    let Some(name) = tool else {
        let mut text = format!("{}\n\nusage:\n  medium FILE\n", version());
        text += "  medium TOOL ...\n\ntools:\n";
        for entry in TOOLS {
            text += &format!("  {:<14} {}\n", entry.name, entry.what);
        }
        text += "\n`medium help TOOL` says more about one. Nothing is ever overwritten.";
        return Ok(text);
    };
    let entry = find(name).ok_or_else(|| format!("there is no tool {name}. See `medium help`"))?;
    let mut text = format!("{}\n\nusage: medium {}\n", entry.what, entry.usage);
    if !["info", "help"].contains(&entry.name) {
        text += "\nFor many files, give --out-dir FOLDER in place of -o";
        if entry.name == "convert" {
            text += ", and --to-format such as jpg";
        }
        text += ".\n";
    }
    if entry.name == "convert" {
        text += "--quality is for JPEG, video, MP3 and Opus; 50 is usual for video and sound.\n";
        text +=
            "--max N makes a video at most N high, or the longer side of a picture at most N.\n";
    }
    if ["cut", "convert"].contains(&entry.name) {
        text += "A TIME is in seconds, mm:ss or hh:mm:ss.\n";
    }
    text += "\nexamples:";
    for example in entry.examples {
        text += &format!("\n  medium {example}");
    }
    Ok(text)
}
