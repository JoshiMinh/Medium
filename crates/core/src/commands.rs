// Copyright © 2026 StackBase Inc. All rights reserved.

//! The command registry: everything a user can tell the app to do. Shortcuts, the command line
//! and later menus and the command palette all read it.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open(PathBuf),
    Quit,
}

/// How to make a command from what the user typed or pressed.
pub enum Make {
    /// Needs nothing else, so a shortcut can run it.
    Plain(fn() -> Command),
    /// Needs a file.
    WithPath(fn(PathBuf) -> Command),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shortcut {
    /// Ctrl on Windows and Linux, Command on macOS.
    pub primary: bool,
    /// Lower case.
    pub key: char,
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
        name: "Quit",
        shortcut: Some(Shortcut {
            primary: true,
            key: 'q',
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
        Make::Plain(_) => None,
    })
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
            assert!(!shortcut.key.is_uppercase(), "{}", entry.name);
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
            key: 'q',
        };
        assert_eq!(from_shortcut(unused), None);
    }

    #[test]
    fn a_file_argument_opens_it() {
        assert_eq!(
            from_argument("a film.mkv".into()),
            Some(Command::Open("a film.mkv".into()))
        );
    }
}
