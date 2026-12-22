// Copyright © 2026 StackBase Inc. All rights reserved.

//! The command line: `medium [FILE] [--background] [--exit-after SECONDS]`

use std::ffi::OsString;
use std::time::Duration;

use medium_core::commands::{self, Command};
use medium_platform::Place;

#[derive(Debug, PartialEq)]
pub struct Options {
    /// Run once the window is open.
    pub command: Option<Command>,
    pub place: Place,
    pub exit_after: Option<Duration>,
}

impl Options {
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut options = Self {
            command: None,
            place: Place::Desktop,
            exit_after: None,
        };
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some("--background") => options.place = Place::Background,
                Some("--exit-after") => {
                    let time = arguments
                        .next()
                        .and_then(|value| value.to_str()?.parse().ok())
                        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
                        .ok_or("--exit-after needs a number of seconds")?;
                    options.exit_after = Some(time);
                }
                Some(text) if text.starts_with("--") => {
                    return Err(format!("unknown option {text}"));
                }
                _ if options.command.is_some() => return Err("only one file can be opened".into()),
                _ => options.command = commands::from_argument(argument),
            }
        }
        Ok(options)
    }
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
            place: Place::Background,
            exit_after: Some(Duration::from_millis(1500)),
        };
        let parsed = parse(&["--exit-after", "1.5", "a film.mkv", "--background"]);
        assert_eq!(parsed, Ok(expected));
        assert_eq!(parse(&[]).unwrap().place, Place::Desktop);
    }

    #[test]
    fn rejects_what_it_does_not_understand() {
        for bad in [
            &["--unknown"][..],
            &["--exit-after"],
            &["--exit-after", "-1"],
            &["--exit-after", "soon"],
            &["a.mkv", "b.mkv"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
