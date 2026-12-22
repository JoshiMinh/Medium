// Copyright © 2026 StackBase Inc. All rights reserved.

//! The command registry: everything a user can tell the app to do. Shortcuts, the command line
//! and later menus and the command palette all read it.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open(PathBuf),
    /// Pauses, continues, or plays again from the start after the end.
    PlayOrPause,
    /// Jumps by a number of seconds, backwards if negative.
    Skip(f64),
    /// Jumps to a time in seconds.
    GoTo(f64),
    Quit,
}

impl Command {
    /// Whether holding its shortcut runs it again and again.
    pub fn repeats(&self) -> bool {
        matches!(self, Self::Skip(_))
    }
}

/// How to make a command from what the user typed or pressed.
pub enum Make {
    /// Needs nothing else, so a shortcut can run it.
    Plain(fn() -> Command),
    /// Needs a file.
    WithPath(fn(PathBuf) -> Command),
    /// Needs a time in seconds.
    WithTime(fn(f64) -> Command),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// Lower case.
    Letter(char),
    Space,
    Left,
    Right,
    Home,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shortcut {
    /// Ctrl on Windows and Linux, Command on macOS.
    pub primary: bool,
    pub key: Key,
}

const fn plain(key: Key) -> Option<Shortcut> {
    Some(Shortcut {
        primary: false,
        key,
    })
}

pub struct Entry {
    pub name: &'static str,
    pub shortcut: Option<Shortcut>,
    pub make: Make,
}

pub const COMMANDS: &[Entry] = &[
    Entry {
        name: "Open",
        shortcut: None,
        make: Make::WithPath(Command::Open),
    },
    Entry {
        name: "Play or pause",
        shortcut: plain(Key::Space),
        make: Make::Plain(|| Command::PlayOrPause),
    },
    Entry {
        name: "Back",
        shortcut: plain(Key::Left),
        make: Make::Plain(|| Command::Skip(-5.0)),
    },
    Entry {
        name: "Forward",
        shortcut: plain(Key::Right),
        make: Make::Plain(|| Command::Skip(5.0)),
    },
    Entry {
        name: "Go to start",
        shortcut: plain(Key::Home),
        make: Make::Plain(|| Command::GoTo(0.0)),
    },
    Entry {
        name: "Go to",
        shortcut: None,
        make: Make::WithTime(Command::GoTo),
    },
    Entry {
        name: "Quit",
        shortcut: Some(Shortcut {
            primary: true,
            key: Key::Letter('q'),
        }),
        make: Make::Plain(|| Command::Quit),
    },
];

pub fn from_shortcut(pressed: Shortcut) -> Option<Command> {
    COMMANDS
        .iter()
        .find_map(|entry| match (entry.shortcut, &entry.make) {
            (Some(shortcut), Make::Plain(make)) if shortcut == pressed => Some(make()),
            _ => None,
        })
}

/// An argument that is not an option is a file for the command that takes one.
pub fn from_argument(argument: OsString) -> Option<Command> {
    COMMANDS.iter().find_map(|entry| match entry.make {
        Make::WithPath(make) => Some(make(PathBuf::from(&argument))),
        Make::Plain(_) | Make::WithTime(_) => None,
    })
}

/// Reads a command from its name, or from `name=value` if it needs something.
pub fn from_text(text: &str) -> Option<Command> {
    let (name, value) = match text.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (text, None),
    };
    let entry = COMMANDS.iter().find(|entry| entry.name == name)?;
    match (&entry.make, value) {
        (Make::Plain(make), None) => Some(make()),
        (Make::WithPath(make), Some(path)) => Some(make(path.into())),
        (Make::WithTime(make), Some(time)) => {
            let time = time.parse().ok();
            time.filter(|t: &f64| t.is_finite()).map(make)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_shortcuts_are_unique() {
        for (i, a) in COMMANDS.iter().enumerate() {
            for b in &COMMANDS[i + 1..] {
                assert_ne!(a.name, b.name);
                assert!(
                    a.shortcut.is_none() || a.shortcut != b.shortcut,
                    "{} and {} share a shortcut",
                    a.name,
                    b.name
                );
            }
        }
    }

    #[test]
    fn every_shortcut_runs_its_command() {
        for entry in COMMANDS {
            let Some(shortcut) = entry.shortcut else {
                continue;
            };
            if let Key::Letter(letter) = shortcut.key {
                assert!(!letter.is_uppercase(), "{}", entry.name);
            }
            let Make::Plain(make) = entry.make else {
                panic!(
                    "{} needs an argument, so it can't have a shortcut",
                    entry.name
                );
            };
            assert_eq!(from_shortcut(shortcut), Some(make()));
        }
        let unused = Shortcut {
            primary: false,
            key: Key::Letter('q'),
        };
        assert_eq!(from_shortcut(unused), None);
    }

    #[test]
    fn reads_commands_from_text() {
        assert_eq!(from_text("Play or pause"), Some(Command::PlayOrPause));
        assert_eq!(from_text("Go to=1.5"), Some(Command::GoTo(1.5)));
        let path = Some(Command::Open("a=b.mkv".into()));
        assert_eq!(from_text("Open=a=b.mkv"), path);
        for bad in ["", "Dance", "Go to", "Go to=", "Go to=NaN", "Quit=1"] {
            assert_eq!(from_text(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_file_argument_opens_it() {
        assert_eq!(
            from_argument("a film.mkv".into()),
            Some(Command::Open("a film.mkv".into()))
        );
    }
}
