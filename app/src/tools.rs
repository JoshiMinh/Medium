// Copyright © 2026 StackBase Inc. All rights reserved.

//! Changes to files from the command line, without a window:
//!
//! ```text
//! medium convert FILE -o NEW [--quality 1..100]
//! medium crop FILE (--rect X,Y,WIDTH,HEIGHT | --ratio 16:9) -o NEW
//! medium resize FILE (--width N | --height N | --max N) -o NEW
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

use medium_edit::{Change, Output, Picture, USUAL_QUALITY};
use medium_media::{Cut, Keep};

const USAGE: &str = "\
convert FILE -o NEW [--quality 1..100]
crop FILE (--rect X,Y,WIDTH,HEIGHT | --ratio 16:9) -o NEW
resize FILE (--width N | --height N | --max N) -o NEW
rotate FILE 90|180|270 -o NEW
flip FILE horizontal|vertical -o NEW
cut FILE [--from TIME] [--to TIME] -o NEW
extract-audio FILE -o NEW
remove-audio FILE -o NEW";

#[derive(Debug, PartialEq)]
pub enum Task {
    Picture { change: Option<Change>, quality: u8 },
    Copy(Cut),
}

#[derive(Debug, PartialEq)]
pub struct Tool {
    pub task: Task,
    pub input: PathBuf,
    pub output: PathBuf,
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
                ("cut", "--from") => from = Some(time(value).ok_or_else(wrong)?),
                ("cut", "--to") => to = Some(time(value).ok_or_else(wrong)?),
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
        let task = match tool {
            "cut" if from.is_none() && to.is_none() => return Err(wrong()),
            "cut" => copy(Keep::All),
            "extract-audio" => copy(Keep::SoundOnly),
            "remove-audio" => copy(Keep::NoSound),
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
            output: output.ok_or_else(wrong)?,
        })
    }

    /// Does the work and says what was done.
    pub fn run(&self) -> Result<String, String> {
        if self.output.symlink_metadata().is_ok() {
            return Err(format!("{} is there already", self.output.display()));
        }
        // Written under another name first, so that no half-finished file gets the wanted one.
        // It keeps the extension, which says what kind of file to write.
        let name = self
            .output
            .file_name()
            .ok_or("the new name is not a file")?;
        let mut unfinished = OsString::from(format!(".medium-{}-", std::process::id()));
        unfinished.push(name);
        let unfinished = self.output.with_file_name(unfinished);
        let done = self.write(&unfinished).and_then(|done| {
            medium_platform::move_file(&unfinished, &self.output).map_err(|e| e.to_string())?;
            Ok(done)
        });
        if done.is_err() {
            let _ = fs::remove_file(&unfinished);
        }
        done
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

/// Seconds from `90`, `1:30` or `0:01:30`.
fn time(text: &str) -> Option<f64> {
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
            &["convert", "a.png", "--quality", "0", "-o", "b.jpg"],
            &["flip", "a.png", "sideways", "-o", "b.png"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
