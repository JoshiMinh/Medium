// Copyright © 2026 StackBase Inc. All rights reserved.

//! The command line:
//!
//! ```text
//! medium [FILE] [--gpu NAME] [--mute] [--stats]
//!        [--at SECONDS COMMAND]... [--background] [--exit-after SECONDS] [--exit-at-end]
//! ```
//!
//! `--at` runs a command from the registry some time after the window became visible, for example
//! `--at 2 "Go to=60"`.

use std::ffi::OsString;
use std::time::Duration;

use medium_core::commands::{self, Command};
use medium_platform::Place;
use medium_render::GpuChoice;

#[derive(Debug, PartialEq)]
pub struct Options {
    /// Run once the window is open.
    pub command: Option<Command>,
    /// Commands to run later.
    pub later: Vec<(Duration, Command)>,
    pub place: Place,
    pub exit_after: Option<Duration>,
    /// Close after the last picture.
    pub exit_at_end: bool,
    pub gpu: GpuChoice,
    pub muted: bool,
    /// Print measurements when closing.
    pub stats: bool,
}

impl Options {
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut options = Self {
            command: None,
            later: Vec::new(),
            place: Place::Desktop,
            exit_after: None,
            exit_at_end: false,
            gpu: GpuChoice::Display,
            muted: false,
            stats: false,
        };
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some("--background") => options.place = Place::Background,
                Some("--exit-at-end") => options.exit_at_end = true,
                Some("--mute") => options.muted = true,
                Some("--stats") => options.stats = true,
                Some("--gpu") => {
                    let name = arguments.next().and_then(|name| name.into_string().ok());
                    options.gpu = GpuChoice::Named(name.ok_or("--gpu needs part of a name")?);
                }
                Some("--exit-after") => {
                    let time = seconds(arguments.next());
                    options.exit_after =
                        Some(time.ok_or("--exit-after needs a number of seconds")?);
                }
                Some("--at") => {
                    let time = seconds(arguments.next()).ok_or("--at needs a number of seconds")?;
                    let command = arguments.next().and_then(|text| text.into_string().ok());
                    let command = command.and_then(|text| commands::from_text(&text));
                    let command = command.ok_or("--at needs the name of a command")?;
                    options.later.push((time, command));
                }
                Some(text) if text.starts_with("--") => {
                    return Err(format!("unknown option {text}"));
                }
                _ if options.command.is_some() => return Err("only one file can be opened".into()),
                _ => options.command = commands::from_argument(argument),
            }
        }
        options.later.sort_by_key(|(time, _)| *time);
        Ok(options)
    }
}

fn seconds(argument: Option<OsString>) -> Option<Duration> {
    let seconds = argument?.to_str()?.parse().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Options, String> {
        Options::parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn reads_a_file_and_options_in_any_order() {
        let expected = Options {
            command: Some(Command::Open("a film.mkv".into())),
            later: vec![
                (Duration::from_secs(1), Command::PlayOrPause),
                (Duration::from_secs(2), Command::GoTo(3.5)),
            ],
            place: Place::Background,
            exit_after: Some(Duration::from_millis(1500)),
            exit_at_end: true,
            gpu: GpuChoice::Named("Intel".into()),
            muted: true,
            stats: true,
        };
        let parsed = parse(&[
            "--exit-after",
            "1.5",
            "a film.mkv",
            "--background",
            "--gpu",
            "Intel",
            "--mute",
            "--at",
            "2",
            "Go to=3.5",
            "--stats",
            "--at",
            "1",
            "Play or pause",
            "--exit-at-end",
        ]);
        assert_eq!(parsed, Ok(expected));
        assert_eq!(parse(&[]).unwrap().place, Place::Desktop);
    }

    #[test]
    fn rejects_what_it_does_not_understand() {
        for bad in [
            &["--unknown"][..],
            &["--exit-after"],
            &["--gpu"],
            &["--exit-after", "-1"],
            &["--exit-after", "soon"],
            &["--at", "1"],
            &["--at", "1", "Dance"],
            &["a.mkv", "b.mkv"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
