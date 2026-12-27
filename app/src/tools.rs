// Copyright © 2026 StackBase Inc. All rights reserved.

//! Changes to files from the command line, without a window:
//!
//! ```text
//! medium convert FILE -o NEW [--quality 1..100]
//! medium convert VIDEO_OR_SOUND -o NEW [--from TIME] [--to TIME]
//! medium crop FILE (--rect X,Y,WIDTH,HEIGHT | --ratio 16:9) -o NEW
//! medium resize FILE (--width N | --height N | --max N) -o NEW
//! medium adjust FILE [--brightness N] [--contrast N] [--saturation N] -o NEW
//! medium rotate FILE 90|180|270 -o NEW
//! medium flip FILE horizontal|vertical -o NEW
//! medium cut FILE [--from TIME] [--to TIME] -o NEW
//! medium extract-audio FILE -o NEW
//! medium remove-audio FILE -o NEW
//! ```
//!
//! The extension of the new name says what kind of file it is. Nothing is ever overwritten.
//! A time is in seconds, or `mm:ss` or `hh:mm:ss`, each with a fraction if wanted.

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use medium_edit::{Adjustments, Change, Gif, Output, Picture, USUAL_QUALITY};
use medium_media::{Cut, Keep, Shots};

const USAGE: &str = "\
convert FILE -o NEW [--quality 1..100] [--from TIME] [--to TIME]
crop FILE (--rect X,Y,WIDTH,HEIGHT | --ratio 16:9) -o NEW
resize FILE (--width N | --height N | --max N) -o NEW
adjust FILE [--brightness N] [--contrast N] [--saturation N] -o NEW   (N from -100 to 100)
rotate FILE 90|180|270 -o NEW
flip FILE horizontal|vertical -o NEW
cut FILE [--from TIME] [--to TIME] -o NEW
extract-audio FILE -o NEW
remove-audio FILE -o NEW";

#[derive(Debug, PartialEq)]
pub enum Task {
    Picture { change: Option<Change>, quality: u8 },
    Copy(Cut),
    Convert { from: Option<f64>, to: Option<f64> },
    Gif { from: Option<f64>, to: Option<f64> },
}

#[derive(Debug, PartialEq)]
pub struct Tool {
    pub task: Task,
    pub input: PathBuf,
    pub output: PathBuf,
}

/// The files that `convert` makes from video and sound. The others are pictures.
const MEDIA: [&str; 8] = ["mp4", "mkv", "webm", "mp3", "opus", "ogg", "flac", "wav"];

/// A GIF has a picture this often, in milliseconds, and is at most this wide and this long.
const GIF_DELAY: u32 = 80;
const GIF_WIDTH: u32 = 480;
const GIF_SECONDS: f64 = 30.0;

fn extension(path: &Path) -> String {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    extension.to_ascii_lowercase()
}

/// Whether the command line asks for a tool. A file with the name of one still opens when it is
/// given alone.
pub fn is_asked_for(arguments: &[OsString]) -> bool {
    let first = arguments.first().and_then(|first| first.to_str());
    arguments.len() > 1 && first.is_some_and(|first| USAGE.lines().any(|line| name(line) == first))
}

fn name(line: &str) -> &str {
    line.split(' ').next().unwrap_or_default()
}

impl Tool {
    pub fn parse(arguments: &[OsString]) -> Result<Self, String> {
        let tool = arguments.first().and_then(|a| a.to_str()).unwrap_or("");
        let usage = USAGE.lines().find(|line| name(line) == tool);
        let usage = format!("usage: medium {}", usage.ok_or("unknown tool")?);
        let wrong = || usage.clone();

        let (mut files, mut output, mut change) = (Vec::new(), None, None);
        let (mut from, mut to, mut quality) = (None, None, USUAL_QUALITY);
        let mut rest = arguments[1..].iter();
        while let Some(argument) = rest.next() {
            let text = argument.to_str();
            if !text.is_some_and(|text| text.starts_with('-')) {
                files.push(argument);
                continue;
            }
            let option = text.unwrap_or_default();
            let value = rest.next().ok_or_else(wrong)?;
            if option == "-o" {
                output = Some(PathBuf::from(value));
                continue;
            }
            let value = value.to_str().ok_or_else(wrong)?;
            let number = || value.parse::<u32>().map_err(|_| wrong());
            match (tool, option) {
                ("cut" | "convert", "--from") => from = Some(time(value).ok_or_else(wrong)?),
                ("cut" | "convert", "--to") => to = Some(time(value).ok_or_else(wrong)?),
                ("convert", "--quality") => {
                    quality = value
                        .parse()
                        .ok()
                        .filter(|q| (1..=100).contains(q))
                        .ok_or_else(wrong)?;
                }
                ("crop", "--rect") => {
                    let parts: Option<Vec<u32>> =
                        value.split(',').map(|part| part.parse().ok()).collect();
                    let Some([x, y, width, height]) = parts.as_deref() else {
                        return Err(wrong());
                    };
                    let (x, y, width, height) = (*x, *y, *width, *height);
                    change = Some(Change::Crop {
                        x,
                        y,
                        width,
                        height,
                    });
                }
                ("crop", "--ratio") => {
                    let (width, height) = value.split_once(':').ok_or_else(wrong)?;
                    change = Some(Change::CropTo {
                        width: width.parse().map_err(|_| wrong())?,
                        height: height.parse().map_err(|_| wrong())?,
                    });
                }
                ("resize", "--width") => change = Some(Change::Width(number()?)),
                ("resize", "--height") => change = Some(Change::Height(number()?)),
                ("resize", "--max") => change = Some(Change::Largest(number()?)),
                ("adjust", "--brightness" | "--contrast" | "--saturation") => {
                    let by = value
                        .parse()
                        .ok()
                        .filter(|by| (-100..=100).contains(by))
                        .ok_or_else(wrong)?;
                    let mut all = match change {
                        Some(Change::Adjust(all)) => all,
                        _ => Adjustments::default(),
                    };
                    match option {
                        "--brightness" => all.brightness = by,
                        "--contrast" => all.contrast = by,
                        _ => all.saturation = by,
                    }
                    change = Some(Change::Adjust(all));
                }
                _ => return Err(wrong()),
            }
        }

        // Turning and flipping take a second word.
        let words = match tool {
            "rotate" | "flip" => 2,
            _ => 1,
        };
        if files.len() != words {
            return Err(wrong());
        }
        if let Some(word) = files.get(1).and_then(|word| word.to_str()) {
            change = Some(match (tool, word) {
                ("rotate", degrees) => Change::Rotate(degrees.parse().map_err(|_| wrong())?),
                ("flip", "horizontal") => Change::FlipHorizontal,
                ("flip", "vertical") => Change::FlipVertical,
                _ => return Err(wrong()),
            });
        }
        let copy = |keep| Task::Copy(Cut { from, to, keep });
        let output = output.ok_or_else(wrong)?;
        // An M4A or AAC file is sound too: converting says why it can't be made.
        let kind = extension(&output);
        let is_media = MEDIA.contains(&kind.as_str()) || ["m4a", "aac"].contains(&kind.as_str());
        let is_timed = from.is_some() || to.is_some();
        let task = match tool {
            "cut" if from.is_none() && to.is_none() => return Err(wrong()),
            "cut" => copy(Keep::All),
            "extract-audio" => copy(Keep::SoundOnly),
            "remove-audio" => copy(Keep::NoSound),
            "convert" if is_media => Task::Convert { from, to },
            // From a video. A picture becomes no GIF.
            "convert" if kind == "gif" => Task::Gif { from, to },
            "convert" if is_timed => return Err(wrong()),
            "convert" => Task::Picture {
                change: None,
                quality,
            },
            _ if change.is_none() => return Err(wrong()),
            _ => Task::Picture { change, quality },
        };
        Ok(Self {
            task,
            input: files[0].into(),
            output,
        })
    }

    /// Does the work and says what was done.
    pub fn run(&self) -> Result<String, String> {
        new_file(&self.output, |to| self.write(to))
    }

    fn write(&self, to: &Path) -> Result<String, String> {
        let saved = format!("saved {}", self.output.display());
        match &self.task {
            Task::Picture { change, quality } => {
                let kind = Output::of(&self.output)?;
                let mut picture = Picture::open(&self.input)?;
                if let Some(change) = change {
                    picture.change(*change)?;
                }
                let file = File::create_new(to).map_err(|e| e.to_string())?;
                picture.save(file, kind, *quality)?;
                let (width, height) = picture.size();
                Ok(format!("{saved}, {width}x{height}"))
            }
            Task::Convert { from, to: until } => {
                medium_media::convert(&self.input, to, *from, *until, &mut |_| true)?;
                Ok(saved)
            }
            Task::Gif { from, to: until } => {
                let count = write_gif(&self.input, to, *from, *until, &mut |_| true)?;
                Ok(format!("{saved}, {count} pictures"))
            }
            Task::Copy(cut) => {
                let copied = medium_media::copy(&self.input, to, *cut)?;
                let mut done = saved;
                if cut.from.is_some_and(|from| from - copied.from > 0.05) {
                    done += &format!(
                        "\nit starts at {:.2} s, on the keyframe before the time asked for",
                        copied.from
                    );
                }
                if copied.left_out > 0 {
                    done += "\nthe subtitles were left out: this kind of file can't hold them";
                }
                Ok(done)
            }
        }
    }
}

/// Makes a file that is not there yet. It is written under another name first, so that no
/// half-finished file gets the wanted one.
pub fn new_file<T>(
    output: &Path,
    write: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    if output.symlink_metadata().is_ok() {
        return Err(format!("{} is there already", output.display()));
    }
    // It keeps the extension, which says what kind of file to write.
    let name = output.file_name().ok_or("the new name is not a file")?;
    let mut unfinished = OsString::from(format!(".medium-{}-", std::process::id()));
    unfinished.push(name);
    let unfinished = output.with_file_name(unfinished);
    let done = write(&unfinished).and_then(|done| {
        medium_platform::move_file(&unfinished, output).map_err(|e| e.to_string())?;
        Ok(done)
    });
    if done.is_err() {
        let _ = fs::remove_file(&unfinished);
    }
    done
}

/// Writes a part of a video as a GIF. `progress` hears how much is done, and stops it by
/// returning false.
pub fn write_gif(
    input: &Path,
    output: &Path,
    from: Option<f64>,
    to: Option<f64>,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<u32, String> {
    let from = from.unwrap_or(0.0);
    let to = to.unwrap_or(f64::INFINITY);
    if to <= from {
        return Err("the end has to come after the start".into());
    }
    let mut shots = Shots::open(input, GIF_WIDTH)?;
    if from > 0.0 {
        shots.seek(from)?;
    }
    let file = File::create_new(output).map_err(|e| e.to_string())?;
    let mut gif = Gif::new(file, GIF_DELAY)?;
    let step = f64::from(GIF_DELAY) / 1000.0;
    // When the next picture of the GIF is due.
    let (mut due, mut count) = (from, 0);
    while let Some(shot) = shots.next(due - 0.001)? {
        if shot.time >= to {
            break;
        }
        let length = to.min(from + GIF_SECONDS) - from;
        if !progress(((shot.time - from) / length).clamp(0.0, 1.0)) {
            return Err("stopped".into());
        }
        // Longer ones take very much room.
        if due - from >= GIF_SECONDS {
            return Err("a GIF is at most 30 seconds. Say which part with --from and --to".into());
        }
        // A video with few pictures a second shows one of them more than once.
        while due <= shot.time + 0.001 && due < to {
            gif.add(
                (shot.width, shot.height),
                shot.pixels.clone(),
                shot.orientation,
            )?;
            due += step;
            count += 1;
        }
    }
    match count {
        0 => Err("that part of the file has no pictures".into()),
        _ => Ok(count),
    }
}

/// Seconds from `90`, `1:30` or `0:01:30`.
pub fn time(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    parts.iter().try_fold(0.0, |total, part| {
        let value: f64 = part
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite() && *v >= 0.0)?;
        Some(total * 60.0 + value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Tool, String> {
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        Tool::parse(&arguments)
    }

    #[test]
    fn reads_the_tools() {
        let cut = parse(&[
            "cut", "a.mp4", "--from", "1:30", "--to", "100", "-o", "b.mp4",
        ]);
        let expected = Cut {
            from: Some(90.0),
            to: Some(100.0),
            keep: Keep::All,
        };
        assert_eq!(cut.unwrap().task, Task::Copy(expected));
        let turned = parse(&["rotate", "a.png", "90", "-o", "b.png"]).unwrap();
        let expected = Task::Picture {
            change: Some(Change::Rotate(90)),
            quality: USUAL_QUALITY,
        };
        assert_eq!(turned.task, expected);
        for bad in [
            &["cut", "a.mp4", "-o", "b.mp4"][..],
            &["crop", "a.png", "-o", "b.png"],
            &["convert", "a.png"],
            &["convert", "a.png", "--from", "1", "-o", "b.jpg"],
            &["convert", "a.png", "--from", "1", "-o", "b.jpg"],
            &["convert", "a.png", "--quality", "0", "-o", "b.jpg"],
            &["flip", "a.png", "sideways", "-o", "b.png"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
