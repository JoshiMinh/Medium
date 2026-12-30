// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! `medium info`: what a file is made of, for a person or as JSON for a script.

use std::fmt::Write as _;
use std::path::Path;

use medium_core::formats::{self, Kind};
use medium_edit::Picture;
use medium_media::{AboutStream, Input};

use crate::media_details::About;

/// A value of JSON, as far as this needs it.
enum Value {
    Text(String),
    Number(f64),
    Group(Vec<(String, Value)>),
}

pub fn info(path: &Path, json: bool) -> Result<String, String> {
    let file = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !file.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    let found = formats::identify_file(path).map_err(|e| e.to_string())?;
    let kind = found.map(|format| format.kind).or(formats::kind_of(path));
    let (mut lines, mut values) = (Vec::new(), Vec::new());
    values.push(("file".to_string(), Value::Text(path.display().to_string())));
    values.push(("bytes".to_string(), Value::Number(file.len() as f64)));
    if kind == Some(Kind::Picture) {
        picture(path, &mut lines, &mut values)?;
    } else {
        media(path, &mut lines, &mut values)?;
    }
    if json {
        let mut text = String::new();
        write_json(&mut text, &Value::Group(values));
        return Ok(text);
    }
    let lines: Vec<String> = lines
        .iter()
        .map(|(label, value)| format!("{label:<12} {value}"))
        .collect();
    Ok(lines.join("\n"))
}

type Lines = Vec<(&'static str, String)>;
type Values = Vec<(String, Value)>;

fn picture(path: &Path, lines: &mut Lines, values: &mut Values) -> Result<(), String> {
    let (width, height) = Picture::open(path)?.size();
    *lines = medium_images::details::rows(path, (width, height));
    values.push(("kind".into(), Value::Text("picture".into())));
    let notes = lines
        .iter()
        .map(|(label, value)| (key(label), Value::Text(value.clone())))
        .filter(|(label, _)| label != "size" && label != "file_size")
        .collect();
    values.push(("width".into(), Value::Number(width.into())));
    values.push(("height".into(), Value::Number(height.into())));
    values.push(("details".into(), Value::Group(notes)));
    Ok(())
}

fn media(path: &Path, lines: &mut Lines, values: &mut Values) -> Result<(), String> {
    let input = Input::open(path).map_err(|e| e.in_plain_words())?;
    let video = input.video().map_err(|e| e.in_plain_words())?;
    let sound = input.audio().map_err(|e| e.in_plain_words())?;
    if video.is_none() && sound.is_none() {
        return Err("there is no video, sound or picture in this file".into());
    }
    let about = About::of(&input, video.as_ref(), &[], sound.as_ref());
    *lines = about.rows(None, "", 0);
    // Nothing is playing.
    lines.retain(|(label, _)| *label != "Dropped");
    let kind = if video.is_some() { "video" } else { "audio" };
    values.push(("kind".into(), Value::Text(kind.into())));
    values.push(("container".into(), Value::Text(input.container())));
    if let Some(length) = input.duration() {
        lines.insert(0, ("Length", length_of(length)));
        values.push(("seconds".into(), Value::Number(length)));
    }
    values.push(("bit_rate".into(), Value::Number(input.bit_rate() as f64)));
    for (name, stream) in [("video", &video), ("sound", &sound)] {
        if let Some(stream) = stream {
            values.push((
                name.into(),
                Value::Group(stream_values(&input.about(stream))),
            ));
        }
    }
    Ok(())
}

/// What the file doesn't say is left out.
fn stream_values(stream: &AboutStream) -> Values {
    let texts = [
        ("codec", &stream.codec),
        ("profile", &stream.profile),
        ("layout", &stream.layout),
    ];
    let numbers = [
        ("bit_rate", stream.bit_rate as f64),
        ("width", stream.width.into()),
        ("height", stream.height.into()),
        ("frame_rate", stream.frame_rate),
        ("sample_rate", stream.sample_rate.into()),
        ("channels", stream.channels.into()),
    ];
    let texts = texts
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(name, text)| (name.to_string(), Value::Text(text.clone())));
    let numbers = numbers
        .into_iter()
        .filter(|(_, number)| *number > 0.0)
        .map(|(name, number)| (name.to_string(), Value::Number(number)));
    texts.chain(numbers).collect()
}

/// Such as `1:02:03.4`.
fn length_of(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    let (minutes, rest) = (tenths / 600, tenths % 600);
    let (hours, minutes) = (minutes / 60, minutes % 60);
    let seconds = format!("{:02}.{}", rest / 10, rest % 10);
    match hours {
        0 => format!("{minutes}:{seconds}"),
        _ => format!("{hours}:{minutes:02}:{seconds}"),
    }
}

/// `File size` becomes `file_size`.
fn key(label: &str) -> String {
    label.to_ascii_lowercase().replace(' ', "_")
}

fn write_json(to: &mut String, value: &Value) {
    match value {
        Value::Text(text) => write_text(to, text),
        Value::Number(number) if number.is_finite() => {
            let _ = write!(to, "{number}");
        }
        Value::Number(_) => to.push_str("null"),
        Value::Group(all) => {
            to.push('{');
            for (at, (name, value)) in all.iter().enumerate() {
                if at > 0 {
                    to.push(',');
                }
                write_text(to, name);
                to.push(':');
                write_json(to, value);
            }
            to.push('}');
        }
    }
}

fn write_text(to: &mut String, text: &str) {
    to.push('"');
    for letter in text.chars() {
        match letter {
            '"' | '\\' => {
                to.push('\\');
                to.push(letter);
            }
            control if control < ' ' => {
                let _ = write!(to, "\\u{:04x}", u32::from(control));
            }
            _ => to.push(letter),
        }
    }
    to.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_json_and_times() {
        let group = Value::Group(vec![
            ("a\"b".into(), Value::Text("c\\d\n".into())),
            ("n".into(), Value::Number(2.5)),
        ]);
        let mut text = String::new();
        write_json(&mut text, &group);
        assert_eq!(text, r#"{"a\"b":"c\\d\u000a","n":2.5}"#);
        assert_eq!(length_of(5.0), "0:05.0");
        assert_eq!(length_of(3723.4), "1:02:03.4");
        assert_eq!(key("File size"), "file_size");
    }
}
