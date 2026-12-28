// Copyright © 2026 StackBase Inc. All rights reserved.

//! The command registry: everything a user can tell the app to do. Shortcuts, the command line
//! and later menus and the command palette all read it.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::formats::Kind;
use crate::settings::{self, Id, Level, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open(PathBuf),
    /// Lets the user choose a file to open.
    ChooseFile,
    /// Opens the file before this one in its folder or playlist.
    Previous,
    Next,
    /// Plays an entry of the folder or playlist, counted from 1.
    PlayEntry(usize),
    /// Takes an entry out of the list, counted from 1.
    RemoveEntry(usize),
    /// Moves an entry one place up or down in the list.
    MoveEntry(usize, bool),
    /// Lets the user choose a file to add to the list.
    AddToList,
    /// Saves the list as a playlist file.
    SaveList,
    /// Plays the entries in a random order, or in that of the list again.
    Shuffle,
    /// Repeats the list, then only the open entry, then nothing.
    Repeat,
    /// Pauses, continues, or plays again from the start after the end.
    PlayOrPause,
    /// Jumps by a number of steps, backwards if negative. The user sets how long they are. A picture
    /// has no time, so there it opens the next or previous file.
    Skip(f64),
    /// Jumps to a time in seconds.
    GoTo(f64),
    /// Pauses and shows the picture after the one on the screen, or with `false` the one before.
    StepFrame(bool),
    /// Marks where the part to repeat starts, then where it ends, then repeats no part again.
    RepeatPart,
    /// Plays faster by a number of steps, or slower if negative.
    ChangeSpeed(f64),
    /// Plays at a speed, where 1 is the usual one.
    SetSpeed(f64),
    /// Sets the volume, from 0 to 1.
    SetVolume(f64),
    /// Makes it louder by a number of steps, or quieter if negative. The user sets their size.
    ChangeVolume(f64),
    /// Makes the sound come later by this many seconds, or earlier if below zero.
    ShiftSound(f64),
    /// Goes to the next chapter or bookmark, or back.
    Chapter(bool),
    /// Marks the place in a video or music, or removes the mark there.
    Bookmark,
    /// Turns sound off or on.
    Mute,
    /// Plays the next sound track of the file, and the first one after the last.
    NextSoundTrack,
    /// Turns night mode on or off.
    NightMode,
    /// Opens the panel that edits the picture or trims the file, or closes it.
    Edit,
    /// Opens the panel that converts the file, or closes it.
    Convert,
    /// Shows the next subtitles, or none after the last ones.
    NextSubtitles,
    /// Shows the words of the song, or hides them.
    Lyrics,
    /// Shows subtitles this many seconds later, or earlier if negative.
    ShiftSubtitles(f64),
    /// Makes subtitles this many times as large as usual.
    SizeSubtitles(f64),
    /// Adds to their size.
    GrowSubtitles(f64),
    /// Enlarges a picture by a factor, or reduces it if that is below 1.
    ZoomBy(f64),
    /// Shows a picture at a scale. At 1, each of its pixels is one of the display.
    ZoomTo(f64),
    /// Shows all of a picture.
    Fit,
    /// Turns a picture by quarters clockwise.
    Rotate(u8),
    /// Looks further right and down in an enlarged picture, by parts of the window.
    Look(f64, f64),
    /// Shows the thumbnails under pictures, or hides them.
    Thumbnails,
    /// Fills the screen, or returns to the window.
    FullScreen,
    LeaveFullScreen,
    /// Puts the window into the taskbar.
    Minimise,
    /// Makes the window as large as the display allows, or as large as before.
    Maximise,
    /// Shows the pictures of the folder or playlist one after another, or stops that.
    Slideshow,
    /// Shows what the file of a picture says about it, or hides that.
    Details,
    /// Opens the list that finds commands and recent files by name, or closes it.
    Palette,
    /// Opens or closes the settings.
    Settings,
    /// Changes a setting.
    Set(Id, Value),
    /// Opens the video, music or picture that was shown last.
    OpenRecent(Kind),
    /// Moves the open file to the Recycle Bin.
    Delete,
    /// Asks for a new name of the open file, or stops asking.
    Rename,
    RenameTo(String),
    /// Lets the user choose a folder for the open file.
    Move,
    /// Moves the open file into the folder that the last one went to.
    MoveAgain,
    MoveTo(PathBuf),
    /// Takes the last delete, rename or move back.
    Undo,
    /// Records nothing and shows nothing of the past, or ends that again.
    PrivateMode,
    ClearHistory,
    Quit,
}

impl Command {
    /// Whether holding its shortcut runs it again and again.
    pub fn repeats(&self) -> bool {
        matches!(
            self,
            Self::Skip(_)
                | Self::StepFrame(_)
                | Self::ChangeSpeed(_)
                | Self::ChangeVolume(_)
                | Self::ShiftSound(_)
                | Self::Chapter(_)
                | Self::Previous
                | Self::Next
                | Self::ShiftSubtitles(_)
                | Self::GrowSubtitles(_)
                | Self::ZoomBy(_)
                | Self::Look(..)
        )
    }
}

/// How to make a command from what the user typed or pressed.
pub enum Make {
    /// Needs nothing else, so a shortcut can run it.
    Plain(fn() -> Command),
    /// Needs a file.
    WithPath(fn(PathBuf) -> Command),
    /// Needs a number, for example a time in seconds.
    WithNumber(fn(f64) -> Command),
    /// Needs a text, and may not understand it.
    WithText(fn(&str) -> Option<Command>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// Lower case.
    Letter(char),
    Space,
    Left,
    Right,
    Up,
    Down,
    Home,
    PageUp,
    PageDown,
    Escape,
    Delete,
    /// F1 and so on.
    Function(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shortcut {
    /// Ctrl on Windows and Linux, Command on macOS.
    pub primary: bool,
    /// Counts only while a picture is larger than the window. Then it goes before the same key
    /// without this.
    pub zoomed: bool,
    /// Held together with Shift. Keys without such a shortcut ignore Shift.
    pub shift: bool,
    pub key: Key,
}

impl Shortcut {
    /// How to write it for the user.
    fn text(&self, primary_key: &str) -> String {
        let key = match self.key {
            Key::Letter(letter) => letter.to_uppercase().to_string(),
            Key::Function(number) => format!("F{number}"),
            Key::PageUp => "Page Up".into(),
            Key::PageDown => "Page Down".into(),
            key => format!("{key:?}"),
        };
        let key = match self.shift {
            true => format!("Shift+{key}"),
            false => key,
        };
        match self.primary {
            true => format!("{primary_key}+{key}"),
            false => key,
        }
    }
}

const fn plain(key: Key) -> Shortcut {
    Shortcut {
        primary: false,
        zoomed: false,
        shift: false,
        key,
    }
}

const fn primary(key: Key) -> Shortcut {
    Shortcut {
        primary: true,
        ..plain(key)
    }
}

const fn zoomed(key: Key) -> Shortcut {
    Shortcut {
        zoomed: true,
        ..plain(key)
    }
}

const fn shifted(key: Key) -> Shortcut {
    Shortcut {
        shift: true,
        ..plain(key)
    }
}

/// How much one step changes the playback speed, and how far it goes.
pub const SPEED_STEP: f64 = 0.25;
pub const SPEEDS: std::ops::RangeInclusive<f64> = 0.25..=4.0;

/// How much one step enlarges.
pub const ZOOM_STEP: f64 = 1.25;

/// How far one step looks, as a part of the window.
const LOOK_STEP: f64 = 0.1;

pub struct Entry {
    pub name: &'static str,
    /// The first one is shown to the user.
    pub shortcuts: &'static [Shortcut],
    pub make: Make,
}

/// The name of the command that opens the palette.
pub const PALETTE: &str = "Command palette";

pub const COMMANDS: &[Entry] = &[
    Entry {
        name: "Open",
        shortcuts: &[],
        make: Make::WithPath(Command::Open),
    },
    Entry {
        name: "Open file",
        shortcuts: &[primary(Key::Letter('o'))],
        make: Make::Plain(|| Command::ChooseFile),
    },
    Entry {
        name: "Previous",
        shortcuts: &[plain(Key::Left), plain(Key::PageUp)],
        make: Make::Plain(|| Command::Previous),
    },
    Entry {
        name: "Next",
        shortcuts: &[plain(Key::Right), plain(Key::PageDown)],
        make: Make::Plain(|| Command::Next),
    },
    Entry {
        name: "Play entry",
        shortcuts: &[],
        // Numbers below 0 become 0, and there is no such entry.
        make: Make::WithNumber(|number| Command::PlayEntry(number as usize)),
    },
    Entry {
        name: "Remove entry",
        shortcuts: &[],
        make: Make::WithNumber(|number| Command::RemoveEntry(number as usize)),
    },
    Entry {
        name: "Move entry up",
        shortcuts: &[],
        make: Make::WithNumber(|number| Command::MoveEntry(number as usize, true)),
    },
    Entry {
        name: "Move entry down",
        shortcuts: &[],
        make: Make::WithNumber(|number| Command::MoveEntry(number as usize, false)),
    },
    Entry {
        name: "Add to list",
        shortcuts: &[],
        make: Make::Plain(|| Command::AddToList),
    },
    Entry {
        name: "Save list",
        shortcuts: &[],
        make: Make::Plain(|| Command::SaveList),
    },
    // The next two have the shortcuts of the players that come with Windows.
    Entry {
        name: "Shuffle",
        shortcuts: &[primary(Key::Letter('h'))],
        make: Make::Plain(|| Command::Shuffle),
    },
    Entry {
        name: "Repeat",
        shortcuts: &[primary(Key::Letter('t'))],
        make: Make::Plain(|| Command::Repeat),
    },
    Entry {
        name: "Play or pause",
        shortcuts: &[plain(Key::Space)],
        make: Make::Plain(|| Command::PlayOrPause),
    },
    Entry {
        name: "Back",
        shortcuts: &[plain(Key::Letter('a'))],
        make: Make::Plain(|| Command::Skip(-1.0)),
    },
    Entry {
        name: "Forward",
        shortcuts: &[plain(Key::Letter('d'))],
        make: Make::Plain(|| Command::Skip(1.0)),
    },
    Entry {
        name: "Previous frame",
        shortcuts: &[plain(Key::Letter(','))],
        make: Make::Plain(|| Command::StepFrame(false)),
    },
    Entry {
        name: "Next frame",
        shortcuts: &[plain(Key::Letter('.'))],
        make: Make::Plain(|| Command::StepFrame(true)),
    },
    Entry {
        name: "Repeat a part",
        shortcuts: &[plain(Key::Letter('p'))],
        make: Make::Plain(|| Command::RepeatPart),
    },
    Entry {
        name: "Go to start",
        shortcuts: &[plain(Key::Home)],
        make: Make::Plain(|| Command::GoTo(0.0)),
    },
    Entry {
        name: "Go to",
        shortcuts: &[],
        make: Make::WithNumber(Command::GoTo),
    },
    Entry {
        name: "Slower",
        shortcuts: &[shifted(Key::Letter('a'))],
        make: Make::Plain(|| Command::ChangeSpeed(-1.0)),
    },
    Entry {
        name: "Faster",
        shortcuts: &[shifted(Key::Letter('d'))],
        make: Make::Plain(|| Command::ChangeSpeed(1.0)),
    },
    Entry {
        name: "Speed",
        shortcuts: &[],
        make: Make::WithNumber(Command::SetSpeed),
    },
    Entry {
        name: "Volume",
        shortcuts: &[],
        make: Make::WithNumber(Command::SetVolume),
    },
    Entry {
        name: "Louder",
        shortcuts: &[plain(Key::Up)],
        make: Make::Plain(|| Command::ChangeVolume(1.0)),
    },
    Entry {
        name: "Quieter",
        shortcuts: &[plain(Key::Down)],
        make: Make::Plain(|| Command::ChangeVolume(-1.0)),
    },
    Entry {
        name: "Mute",
        shortcuts: &[plain(Key::Letter('m'))],
        make: Make::Plain(|| Command::Mute),
    },
    Entry {
        name: "Sound track",
        shortcuts: &[plain(Key::Letter('b'))],
        make: Make::Plain(|| Command::NextSoundTrack),
    },
    Entry {
        name: "Subtitles",
        shortcuts: &[plain(Key::Letter('s'))],
        make: Make::Plain(|| Command::NextSubtitles),
    },
    Entry {
        name: "Lyrics",
        shortcuts: &[plain(Key::Letter('y'))],
        make: Make::Plain(|| Command::Lyrics),
    },
    Entry {
        name: "Sound earlier",
        shortcuts: &[plain(Key::Letter('j'))],
        make: Make::Plain(|| Command::ShiftSound(-0.1)),
    },
    Entry {
        name: "Sound later",
        shortcuts: &[plain(Key::Letter('k'))],
        make: Make::Plain(|| Command::ShiftSound(0.1)),
    },
    Entry {
        name: "Previous chapter",
        shortcuts: &[primary(Key::Left)],
        make: Make::Plain(|| Command::Chapter(false)),
    },
    Entry {
        name: "Next chapter",
        shortcuts: &[primary(Key::Right)],
        make: Make::Plain(|| Command::Chapter(true)),
    },
    Entry {
        name: "Bookmark",
        shortcuts: &[primary(Key::Letter('b'))],
        make: Make::Plain(|| Command::Bookmark),
    },
    Entry {
        name: "Edit",
        shortcuts: &[plain(Key::Letter('e'))],
        make: Make::Plain(|| Command::Edit),
    },
    Entry {
        name: "Convert",
        shortcuts: &[plain(Key::Letter('c'))],
        make: Make::Plain(|| Command::Convert),
    },
    Entry {
        name: "Night mode",
        shortcuts: &[plain(Key::Letter('n'))],
        make: Make::Plain(|| Command::NightMode),
    },
    Entry {
        name: "Subtitles earlier",
        shortcuts: &[plain(Key::Letter('g'))],
        make: Make::Plain(|| Command::ShiftSubtitles(-0.1)),
    },
    Entry {
        name: "Subtitles later",
        shortcuts: &[plain(Key::Letter('h'))],
        make: Make::Plain(|| Command::ShiftSubtitles(0.1)),
    },
    Entry {
        name: "Subtitle size",
        shortcuts: &[],
        make: Make::WithNumber(Command::SizeSubtitles),
    },
    Entry {
        name: "Larger subtitles",
        shortcuts: &[primary(Key::Up)],
        make: Make::Plain(|| Command::GrowSubtitles(0.1)),
    },
    Entry {
        name: "Smaller subtitles",
        shortcuts: &[primary(Key::Down)],
        make: Make::Plain(|| Command::GrowSubtitles(-0.1)),
    },
    Entry {
        name: "Zoom in",
        shortcuts: &[
            plain(Key::Letter('+')),
            plain(Key::Letter('=')),
            primary(Key::Letter('+')),
            primary(Key::Letter('=')),
        ],
        make: Make::Plain(|| Command::ZoomBy(ZOOM_STEP)),
    },
    Entry {
        name: "Zoom out",
        shortcuts: &[plain(Key::Letter('-')), primary(Key::Letter('-'))],
        make: Make::Plain(|| Command::ZoomBy(1.0 / ZOOM_STEP)),
    },
    Entry {
        name: "Zoom",
        shortcuts: &[],
        make: Make::WithNumber(Command::ZoomTo),
    },
    Entry {
        name: "Full size",
        shortcuts: &[plain(Key::Letter('1')), primary(Key::Letter('1'))],
        make: Make::Plain(|| Command::ZoomTo(1.0)),
    },
    Entry {
        name: "Fit to window",
        shortcuts: &[plain(Key::Letter('0')), primary(Key::Letter('0'))],
        make: Make::Plain(|| Command::Fit),
    },
    Entry {
        name: "Rotate",
        shortcuts: &[plain(Key::Letter('r')), primary(Key::Letter('r'))],
        make: Make::Plain(|| Command::Rotate(1)),
    },
    Entry {
        name: "Rotate left",
        shortcuts: &[plain(Key::Letter('l'))],
        make: Make::Plain(|| Command::Rotate(3)),
    },
    Entry {
        name: "Look left",
        shortcuts: &[zoomed(Key::Left)],
        make: Make::Plain(|| Command::Look(-LOOK_STEP, 0.0)),
    },
    Entry {
        name: "Look right",
        shortcuts: &[zoomed(Key::Right)],
        make: Make::Plain(|| Command::Look(LOOK_STEP, 0.0)),
    },
    Entry {
        name: "Look up",
        shortcuts: &[zoomed(Key::Up)],
        make: Make::Plain(|| Command::Look(0.0, -LOOK_STEP)),
    },
    Entry {
        name: "Look down",
        shortcuts: &[zoomed(Key::Down)],
        make: Make::Plain(|| Command::Look(0.0, LOOK_STEP)),
    },
    Entry {
        name: "Thumbnails",
        shortcuts: &[plain(Key::Letter('t'))],
        make: Make::Plain(|| Command::Thumbnails),
    },
    Entry {
        name: "Details",
        shortcuts: &[plain(Key::Letter('i'))],
        make: Make::Plain(|| Command::Details),
    },
    Entry {
        name: "Slideshow",
        shortcuts: &[plain(Key::Function(5))],
        make: Make::Plain(|| Command::Slideshow),
    },
    Entry {
        name: "Full screen",
        shortcuts: &[plain(Key::Letter('f')), plain(Key::Function(11))],
        make: Make::Plain(|| Command::FullScreen),
    },
    Entry {
        name: "Leave full screen",
        shortcuts: &[plain(Key::Escape)],
        make: Make::Plain(|| Command::LeaveFullScreen),
    },
    Entry {
        name: "Minimise",
        shortcuts: &[],
        make: Make::Plain(|| Command::Minimise),
    },
    Entry {
        name: "Maximise",
        shortcuts: &[],
        make: Make::Plain(|| Command::Maximise),
    },
    Entry {
        name: PALETTE,
        shortcuts: &[primary(Key::Letter('k'))],
        make: Make::Plain(|| Command::Palette),
    },
    Entry {
        name: "Settings",
        shortcuts: &[primary(Key::Letter(','))],
        make: Make::Plain(|| Command::Settings),
    },
    Entry {
        name: "Set",
        shortcuts: &[],
        make: Make::WithText(|text| {
            let (id, value) = settings::from_text(text)?;
            // What the app only remembers has commands of its own.
            let is_hidden = settings::Entry::of(id).level == Level::Hidden;
            (!is_hidden).then_some(Command::Set(id, value))
        }),
    },
    Entry {
        name: "Reset",
        shortcuts: &[],
        make: Make::WithText(|key| {
            settings::find(key).map(|entry| Command::Set(entry.id, entry.usual()))
        }),
    },
    Entry {
        name: "Open recent",
        shortcuts: &[],
        make: Make::WithText(|text| {
            let kind = match text {
                "video" => Kind::Video,
                "music" => Kind::Audio,
                "pictures" => Kind::Picture,
                _ => return None,
            };
            Some(Command::OpenRecent(kind))
        }),
    },
    Entry {
        name: "Delete",
        shortcuts: &[plain(Key::Delete)],
        make: Make::Plain(|| Command::Delete),
    },
    Entry {
        name: "Rename",
        shortcuts: &[plain(Key::Function(2))],
        make: Make::Plain(|| Command::Rename),
    },
    Entry {
        name: "Rename to",
        shortcuts: &[],
        make: Make::WithText(|name| Some(Command::RenameTo(name.into()))),
    },
    Entry {
        name: "Move",
        shortcuts: &[plain(Key::Function(6))],
        make: Make::Plain(|| Command::Move),
    },
    Entry {
        name: "Move again",
        shortcuts: &[shifted(Key::Function(6))],
        make: Make::Plain(|| Command::MoveAgain),
    },
    Entry {
        name: "Move to",
        shortcuts: &[],
        make: Make::WithPath(Command::MoveTo),
    },
    Entry {
        name: "Undo",
        shortcuts: &[primary(Key::Letter('z'))],
        make: Make::Plain(|| Command::Undo),
    },
    Entry {
        name: "Private mode",
        shortcuts: &[primary(Key::Letter('p'))],
        make: Make::Plain(|| Command::PrivateMode),
    },
    Entry {
        name: "Clear history",
        shortcuts: &[],
        make: Make::Plain(|| Command::ClearHistory),
    },
    Entry {
        name: "Quit",
        shortcuts: &[primary(Key::Letter('q'))],
        make: Make::Plain(|| Command::Quit),
    },
];

pub fn from_shortcut(pressed: Shortcut) -> Option<Command> {
    let find = |pressed| {
        COMMANDS.iter().find_map(|entry| match &entry.make {
            Make::Plain(make) if entry.shortcuts.contains(&pressed) => Some(make()),
            _ => None,
        })
    };
    let always = Shortcut {
        zoomed: false,
        ..pressed
    };
    let unshifted = |pressed| Shortcut {
        shift: false,
        ..pressed
    };
    find(pressed)
        .or_else(|| find(always))
        .or_else(|| find(unshifted(pressed)))
        .or_else(|| find(unshifted(always)))
}

/// An argument that is not an option is a file for the command that takes one.
pub fn from_argument(argument: OsString) -> Option<Command> {
    COMMANDS.iter().find_map(|entry| match entry.make {
        Make::WithPath(make) => Some(make(PathBuf::from(&argument))),
        Make::Plain(_) | Make::WithNumber(_) | Make::WithText(_) => None,
    })
}

/// The shortcut of a command as the user reads it, such as "Ctrl+O". Empty if it has none.
pub fn shortcut(name: &str, primary_key: &str) -> String {
    let entry = COMMANDS.iter().find(|entry| entry.name == name);
    let first = entry.and_then(|entry| entry.shortcuts.first());
    first.map_or_else(String::new, |shortcut| shortcut.text(primary_key))
}

/// Whether a text has every word of a search, in any case.
pub fn has_words(text: &str, search: &str) -> bool {
    let text = text.to_lowercase();
    search
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

/// The commands that need nothing else and whose names have every word of a search. Those that
/// start with the first word come first, and otherwise they keep the order of the registry.
pub fn search(search: &str) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = COMMANDS
        .iter()
        .filter(|entry| matches!(entry.make, Make::Plain(_)) && entry.name != PALETTE)
        .map(|entry| entry.name)
        .filter(|name| has_words(name, search))
        .collect();
    if let Some(first) = search.split_whitespace().next() {
        let first = first.to_lowercase();
        found.sort_by_key(|name| !name.to_lowercase().starts_with(&first));
    }
    found
}

/// The name of a command with its shortcut, such as "Open file (Ctrl+O)".
pub fn hint(name: &str, primary_key: &str) -> String {
    let entry = COMMANDS.iter().find(|entry| entry.name == name);
    match entry.and_then(|entry| entry.shortcuts.first()) {
        Some(shortcut) => format!("{name} ({})", shortcut.text(primary_key)),
        None => name.into(),
    }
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
        (Make::WithNumber(make), Some(number)) => {
            let number = number.parse().ok();
            number.filter(|n: &f64| n.is_finite()).map(make)
        }
        (Make::WithText(make), Some(text)) => make(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_finds_commands_that_need_nothing_else() {
        let found = search("SUB");
        assert_eq!(
            found[..3],
            ["Subtitles", "Subtitles earlier", "Subtitles later"]
        );
        assert!(found.contains(&"Larger subtitles"));
        // All words, in any order. "Subtitle size" needs a number.
        assert_eq!(search("subtitle larger"), ["Larger subtitles"]);
        assert!(!found.contains(&"Subtitle size"));
        assert!(search("").len() > 40);
        assert!(!search("").contains(&PALETTE));
        assert_eq!(shortcut("Open file", "Ctrl"), "Ctrl+O");
    }

    #[test]
    fn names_and_shortcuts_are_unique() {
        for (i, a) in COMMANDS.iter().enumerate() {
            for b in &COMMANDS[i + 1..] {
                assert_ne!(a.name, b.name);
                let shared = a.shortcuts.iter().any(|s| b.shortcuts.contains(s));
                assert!(!shared, "{} and {} share a shortcut", a.name, b.name);
            }
        }
    }

    #[test]
    fn every_shortcut_runs_its_command() {
        let all = |entry: &'static Entry| entry.shortcuts.iter().map(move |s| (entry, *s));
        for (entry, shortcut) in COMMANDS.iter().flat_map(all) {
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
        assert_eq!(from_shortcut(plain(Key::Letter('q'))), None);
    }

    #[test]
    fn arrow_keys_look_around_in_an_enlarged_picture() {
        assert_eq!(from_shortcut(plain(Key::Left)), Some(Command::Previous));
        let look = Some(Command::Look(-LOOK_STEP, 0.0));
        assert_eq!(from_shortcut(zoomed(Key::Left)), look);
        // Every other key does what it always does.
        assert_eq!(from_shortcut(zoomed(Key::PageDown)), Some(Command::Next));
    }

    #[test]
    fn shift_changes_what_only_some_keys_do() {
        let (a, d) = (Key::Letter('a'), Key::Letter('d'));
        assert_eq!(from_shortcut(plain(a)), Some(Command::Skip(-1.0)));
        assert_eq!(from_shortcut(plain(d)), Some(Command::Skip(1.0)));
        assert_eq!(from_shortcut(shifted(a)), Some(Command::ChangeSpeed(-1.0)));
        assert_eq!(from_shortcut(shifted(d)), Some(Command::ChangeSpeed(1.0)));
        // "+" needs Shift on most keyboards.
        let plus = shifted(Key::Letter('+'));
        assert_eq!(from_shortcut(plus), Some(Command::ZoomBy(ZOOM_STEP)));
    }

    #[test]
    fn stepping_and_repeating_keys_leave_the_others_alone() {
        let comma = Key::Letter(',');
        assert_eq!(from_shortcut(plain(comma)), Some(Command::StepFrame(false)));
        assert_eq!(from_shortcut(primary(comma)), Some(Command::Settings));
        // "." needs Shift on some keyboards.
        let dot = shifted(Key::Letter('.'));
        assert_eq!(from_shortcut(dot), Some(Command::StepFrame(true)));
        let p = Key::Letter('p');
        assert_eq!(from_shortcut(plain(p)), Some(Command::RepeatPart));
        assert_eq!(from_shortcut(primary(p)), Some(Command::PrivateMode));
    }

    #[test]
    fn reads_commands_from_text() {
        assert_eq!(from_text("Play or pause"), Some(Command::PlayOrPause));
        assert_eq!(from_text("Go to=1.5"), Some(Command::GoTo(1.5)));
        assert_eq!(from_text("Play entry=3"), Some(Command::PlayEntry(3)));
        assert_eq!(from_text("Play entry=-1"), Some(Command::PlayEntry(0)));
        let path = Some(Command::Open("a=b.mkv".into()));
        assert_eq!(from_text("Open=a=b.mkv"), path);
        let set = |value| Some(Command::Set(Id::SkipTime, Value::Number(value)));
        assert_eq!(from_text("Set=skip-time=10"), set(10.0));
        assert_eq!(from_text("Reset=skip-time"), set(5.0));
        for bad in ["Set=skip-time", "Set=volume=50", "Reset=nothing"] {
            assert_eq!(from_text(bad), None, "{bad}");
        }
        for bad in ["", "Dance", "Go to", "Go to=", "Go to=NaN", "Quit=1"] {
            assert_eq!(from_text(bad), None, "{bad}");
        }
        let music = Some(Command::OpenRecent(Kind::Audio));
        assert_eq!(from_text("Open recent=music"), music);
        assert_eq!(from_text("Open recent=films"), None);
    }

    #[test]
    fn hints_show_the_first_shortcut() {
        assert_eq!(hint("Open file", "Ctrl"), "Open file (Ctrl+O)");
        assert_eq!(hint("Full screen", "Ctrl"), "Full screen (F)");
        assert_eq!(hint("Louder", "Ctrl"), "Louder (Up)");
        assert_eq!(hint("Next", "Ctrl"), "Next (Right)");
        assert_eq!(hint("Volume", "Ctrl"), "Volume");
    }

    #[test]
    fn a_file_argument_opens_it() {
        assert_eq!(
            from_argument("a film.mkv".into()),
            Some(Command::Open("a film.mkv".into()))
        );
    }
}
