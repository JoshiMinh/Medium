// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Draws the interface without a window and uses it like a person would.

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{
    BOX, Drawing, NOTHING, PICTURE, RECENT, SETTINGS, SIZE, VIDEO, WORDS, album, folder, strip,
    views,
};
use medium_core::Look;
use medium_core::commands::{self, Command, Key, Shortcut, ZOOM_STEP};
use medium_core::formats::Kind;
use medium_core::queue::Queue;
use medium_core::settings::{self, Settings};
use medium_render::compiled_shaders;
use medium_ui::{
    Action, Cursor, Edit, Editor, Keyboard, Page, Palette, Panel, Pointer, Recent, Step, Typed,
    View, Zoom,
};

const LOOK: Look = Look {
    contrast: false,
    dark: true,
    accents: None,
    // Otherwise the tests would have to wait.
    motion: false,
};

fn open(view: &View) -> Drawing {
    let drawing = Drawing::open(SIZE, 1.0);
    drawing.interface.show(view, &LOOK);
    drawing
}

fn click(drawing: &Drawing, x: f64, y: f64) -> Vec<Action> {
    for pointer in [Pointer::Moved, Pointer::Pressed, Pointer::Released] {
        drawing.interface.point(pointer(x, y));
    }
    drawing.interface.take_actions()
}

/// The middle of the row of buttons.
const ROW: f64 = SIZE.1 as f64 - 40.0;
/// The left edge of the controls.
const LEFT: f64 = 24.0;
/// Where playing and pausing is.
const MIDDLE: f64 = SIZE.0 as f64 / 2.0;
/// The middle of the seek bar, and its left edge, after the time.
const BAR: f64 = SIZE.1 as f64 - 86.0;
const BAR_LEFT: f64 = LEFT + 64.0 + 12.0;
const BAR_WIDTH: f64 = SIZE.0 as f64 - 2.0 * BAR_LEFT;

#[test]
fn buttons_run_their_commands() {
    let drawing = open(&VIDEO);
    let right = SIZE.0 as f64 - LEFT - 22.0;
    for (x, command) in [
        (MIDDLE, Command::PlayOrPause),
        (right, Command::FullScreen),
        (right - 48.0, Command::MiniWindow),
        (right - 2.0 * 48.0, Command::Settings),
        (right - 3.0 * 48.0, Command::ChooseFile),
    ] {
        assert_eq!(click(&drawing, x, ROW), [Action::Run(command)]);
    }
}

#[test]
fn the_buttons_beside_play_go_through_the_folder() {
    let [first, second, last] = [1, 2, 3].map(|number| folder(number, 3));
    let place = |queue| View {
        queue: Some(queue),
        ..VIDEO
    };
    let (previous, next) = (MIDDLE - 50.0, MIDDLE + 50.0);
    let drawing = open(&place(&second));
    let action = [Action::Run(Command::Previous)];
    assert_eq!(click(&drawing, previous, ROW), action);
    assert_eq!(click(&drawing, next, ROW), [Action::Run(Command::Next)]);
    // Nothing comes before the first and after the last.
    drawing.interface.show(&place(&first), &LOOK);
    assert_eq!(click(&drawing, previous, ROW), []);
    drawing.interface.show(&place(&last), &LOOK);
    for _ in 0..3 {
        assert_eq!(click(&drawing, next, ROW), []);
    }
}

#[test]
fn a_double_click_on_the_picture_fills_the_screen() {
    let drawing = open(&VIDEO);
    assert_eq!(click(&drawing, 640.0, 300.0), []);
    let second = click(&drawing, 640.0, 300.0);
    assert_eq!(second, [Action::Run(Command::FullScreen)]);
}

#[test]
fn the_title_bar_has_the_buttons_of_the_window() {
    let settings = Settings::default();
    let queue = album(40);
    let with_bar = |view| View {
        title_bar: true,
        search_field: true,
        ..view
    };
    let start = View {
        page: Page::Start,
        ..VIDEO
    };
    let opening = View {
        page: Page::Opening,
        ..VIDEO
    };
    let pages = [VIDEO, start, opening, playing(&queue), adjusting(&settings)];
    let mut drawing = open(&VIDEO);
    let right = SIZE.0 as f64;
    for view in pages.map(with_bar) {
        drawing.interface.show(&view, &LOOK);
        drawing.draw();
        assert!(!drawing.interface.is_invisible());
        for (x, command) in [
            (right - 1.0, Command::Quit),
            (right - 23.0, Command::Quit),
            (right - 69.0, Command::Maximise),
            (right - 115.0, Command::Minimise),
        ] {
            let found = click(&drawing, x, 20.0);
            assert_eq!(found, [Action::Run(command)], "{:?}", view.page);
        }
        // Nothing lies below the rest of it, not even the picture.
        for x in (4..1140).step_by(16) {
            for y in [2.0, 20.0, 38.0] {
                let found = click(&drawing, x.into(), y);
                // But the search field in the middle, and the back button at the left.
                let is_back = matches!(view.page, Page::Video | Page::Sound) && x < 44 && y == 20.0;
                match (480..800).contains(&x) && y == 20.0 {
                    true => assert_eq!(found, [Action::Run(Command::Palette)], "{x}"),
                    false if (480..800).contains(&x) => {}
                    false if is_back => assert_eq!(found, [Action::Run(Command::Home)], "{x}"),
                    false => assert_eq!(found, [], "{:?} {x}", view.page),
                }
            }
        }
    }
    // Full screen has none, and neither has a system that draws its own.
    let full_screen = View {
        full_screen: true,
        ..with_bar(VIDEO)
    };
    // At two places, because two clicks at one would fill the screen.
    for (view, x) in [(full_screen, right - 23.0), (VIDEO, right - 69.0)] {
        drawing.interface.show(&view, &LOOK);
        drawing.draw();
        assert_eq!(click(&drawing, x, 20.0), []);
    }
}

#[test]
fn the_keyboard_reaches_the_window_buttons_last() {
    let drawing = open(&View {
        title_bar: true,
        ..VIDEO
    });
    let commands = (0..12).flat_map(|_| {
        drawing.interface.move_focus(false);
        drawing.interface.press_focused();
        drawing.interface.take_actions()
    });
    let commands: Vec<_> = commands.collect();
    let last = [
        Command::FullScreen,
        Command::Home,
        Command::Minimise,
        Command::Maximise,
        Command::Quit,
    ];
    assert_eq!(commands[7..], last.map(Action::Run));
}

#[test]
fn the_seek_bar_follows_the_pointer() {
    let drawing = open(&VIDEO);
    let point = |pointer| drawing.interface.point(pointer);
    let at = |part: f64| BAR_LEFT + BAR_WIDTH * part;
    point(Pointer::Moved(at(0.25), BAR));
    point(Pointer::Pressed(at(0.25), BAR));
    point(Pointer::Moved(at(0.5), BAR));
    // Leaving the window sideways must not lose the seek bar.
    point(Pointer::Moved(at(2.0), BAR - 200.0));
    point(Pointer::Released(at(2.0), BAR - 200.0));
    let (hovers, found): (Vec<_>, Vec<_>) = drawing
        .interface
        .take_actions()
        .into_iter()
        .partition(|action| matches!(action, Action::Point(_)));
    // Where the pointer is, for the picture above the bar, and then that it has left.
    assert!(
        matches!(hovers.first(), Some(Action::Point(Some(_)))),
        "{hovers:?}"
    );
    assert_eq!(hovers.last(), Some(&Action::Point(None)), "{hovers:?}");
    let expected = [
        (Step::Start, 0.25),
        (Step::Move, 0.5),
        (Step::Move, 1.0),
        (Step::End, 1.0),
    ];
    assert_eq!(found.len(), expected.len(), "{found:?}");
    for (action, (step, part)) in found.iter().zip(expected) {
        let Action::Seek(found_step, found_part) = action else {
            panic!("{action:?}");
        };
        assert_eq!(*found_step, step);
        assert!((found_part - part).abs() < 0.002, "{action:?}");
    }
}

#[test]
fn the_volume_slider_sets_the_volume() {
    let drawing = open(&VIDEO);
    // Its middle: 88 wide. To its right are 8, the percentage of 44, 8, and six buttons of 44 with
    // gaps of 4.
    // The middle of the slider, after the button that mutes.
    let x = LEFT + 44.0 + 4.0 + 44.0;
    let actions = click(&drawing, x, ROW);
    let Some(Action::Run(Command::SetVolume(volume))) = actions.first() else {
        panic!("{actions:?}");
    };
    assert!((volume - 0.5).abs() < 0.02, "{volume}");
}

#[test]
fn the_keyboard_reaches_every_button() {
    let drawing = open(&VIDEO);
    let mut found = Vec::new();
    for _ in 0..8 {
        drawing.interface.move_focus(false);
        drawing.interface.press_focused();
        found.extend(drawing.interface.take_actions());
    }
    let expected = [
        Command::PlayOrPause,
        Command::Mute,
        Command::Edit,
        Command::Convert,
        Command::ChooseFile,
        Command::Settings,
        Command::MiniWindow,
        Command::FullScreen,
    ];
    assert_eq!(found, expected.map(Action::Run));
    drawing.interface.move_focus(true);
    drawing.interface.press_focused();
    let back = drawing.interface.take_actions();
    assert_eq!(back, [Action::Run(Command::MiniWindow)]);
}

fn start(recent: &Recent) -> View<'_> {
    View {
        page: Page::Start,
        recent,
        ..VIDEO
    }
}

/// The middle of the line at the bottom of the start page.
const LINE: f64 = SIZE.1 as f64 - 34.0;

#[test]
fn the_start_page_opens_what_was_opened_before() {
    let drawing = open(&start(&RECENT));
    let cards = [
        (207.0, Kind::Video),
        (493.0, Kind::Audio),
        (779.0, Kind::Picture),
    ];
    for (x, kind) in cards {
        let action = [Action::Run(Command::OpenRecent(kind))];
        assert_eq!(click(&drawing, x, 360.0), action);
    }
    for (x, command) in [
        (870.0, Command::PrivateMode),
        (1015.0, Command::ClearHistory),
    ] {
        assert_eq!(click(&drawing, x, LINE), [Action::Run(command)]);
    }
    // Empty panels are no buttons.
    drawing.interface.show(&start(&NOTHING), &LOOK);
    for (x, _) in cards {
        assert_eq!(click(&drawing, x, 360.0), []);
    }
}

#[test]
fn the_keyboard_reaches_the_cards_and_the_line_below() {
    let drawing = open(&start(&RECENT));
    let mut found = Vec::new();
    for _ in 0..10 {
        drawing.interface.move_focus(false);
        drawing.interface.press_focused();
        found.extend(drawing.interface.take_actions());
    }
    // Each card is followed by the button that removes it from the history.
    let expected = [
        Command::ChooseFile,
        Command::OpenRecent(Kind::Video),
        Command::ForgetCard(0),
        Command::OpenRecent(Kind::Audio),
        Command::ForgetCard(1),
        Command::OpenRecent(Kind::Picture),
        Command::ForgetCard(2),
        Command::PrivateMode,
        Command::ClearHistory,
        Command::Settings,
    ];
    assert_eq!(found, expected.map(Action::Run));
}

#[test]
fn the_settings_page_clears_the_history_and_starts_private_mode() {
    let settings = Settings::default();
    let mut drawing = open(&adjusting(&settings));
    go_to(&mut drawing, PRIVACY);
    // The last two, backwards from the search.
    for command in [Command::ClearHistory, Command::PrivateMode] {
        drawing.interface.move_focus(true);
        drawing.interface.press_focused();
        assert_eq!(drawing.interface.take_actions(), [Action::Run(command)]);
    }
}

#[test]
fn the_pointer_shows_what_it_can_do_where_it_is() {
    let drawing = open(&start(&RECENT));
    let at = |x, y| {
        drawing.interface.point(Pointer::Moved(x, y));
        drawing.interface.cursor()
    };
    // A card, a button of the line below, nothing, and the close button of the title bar.
    assert_eq!(at(760.0, 360.0), Cursor::Hand);
    assert_eq!(at(879.0, LINE), Cursor::Hand);
    assert_eq!(at(560.0, 80.0), Cursor::Arrow);
    assert_eq!(at(SIZE.0 as f64 - 23.0, 20.0), Cursor::Arrow);
    // What opens under a resting pointer is noticed when the app says where it is again.
    assert_eq!(at(760.0, 360.0), Cursor::Hand);
    drawing.interface.show(&VIDEO, &LOOK);
    assert_eq!(at(760.0, 360.0), Cursor::Arrow);
    assert_eq!(at(LEFT + 100.0, BAR), Cursor::Hand);
    assert_eq!(at(LEFT + 24.0, ROW), Cursor::Hand);

    drawing.interface.show(&PICTURE, &LOOK);
    assert_eq!(at(640.0, 300.0), Cursor::Arrow);
    let enlarged = View {
        zoom: Some(Zoom {
            fits: false,
            ..PICTURE.zoom.unwrap()
        }),
        ..PICTURE.clone()
    };
    drawing.interface.show(&enlarged, &LOOK);
    assert_eq!(at(641.0, 300.0), Cursor::Grab);
    drawing.interface.point(Pointer::Pressed(641.0, 300.0));
    assert_eq!(at(700.0, 320.0), Cursor::Grabbing);
    drawing.interface.point(Pointer::Released(700.0, 320.0));
    assert_eq!(drawing.interface.cursor(), Cursor::Grab);

    let settings = Settings::default();
    drawing.interface.show(&adjusting(&settings), &LOOK);
    // The search in the sidebar.
    assert_eq!(at(120.0, 96.0), Cursor::Text);
    drawing.interface.point(Pointer::Left);
    assert_eq!(drawing.interface.cursor(), Cursor::Arrow);
}

/// The names are plain text in the .slint files.
#[test]
fn every_command_in_the_interface_exists() {
    let mut count = 0;
    for text in [
        include_str!("../ui/main.slint"),
        include_str!("../ui/parts.slint"),
        include_str!("../ui/title-bar.slint"),
        // "Play entry" gets its number there, and the test of the list presses it.
    ] {
        for start in ["command: \"", "App.run(\""] {
            for part in text.split(start).skip(1) {
                let mut name = part.split('"').next().unwrap().to_string();
                // Such a one gets its number where it is used.
                if name.ends_with('=') {
                    name.push('0');
                }
                assert!(commands::from_text(&name).is_some(), "{name}");
                count += 1;
            }
        }
    }
    assert!(count >= 6, "found only {count}");
}

#[test]
fn draws_only_when_something_changes() {
    let mut drawing = open(&VIDEO);
    assert!(drawing.draw());
    assert!(!drawing.draw());
    drawing.interface.show(&VIDEO, &LOOK);
    assert!(!drawing.draw(), "nothing is new");
    let later = View {
        position: VIDEO.position + 60.0,
        ..VIDEO
    };
    drawing.interface.show(&later, &LOOK);
    assert!(drawing.draw());
    let asleep = View {
        awake: false,
        ..later
    };
    drawing.interface.show(&asleep, &LOOK);
    assert!(drawing.draw());
    // Even an animation without duration needs one more drawing to end.
    drawing.draw();
    let even_later = View {
        position: VIDEO.position + 120.0,
        ..asleep
    };
    drawing.interface.show(&even_later, &LOOK);
    assert!(!drawing.draw(), "the seek bar is hidden");
    assert!(drawing.interface.is_invisible());
}

#[test]
fn sound_tracks_and_subtitles_have_buttons() {
    let drawing = open(&View {
        has_subtitles: true,
        sound_track: "German",
        ..VIDEO
    });
    let right = SIZE.0 as f64 - LEFT - 22.0;
    for (number, command) in [(6.0, Command::SoundMenu), (7.0, Command::SubtitleMenu)] {
        let action = [Action::Run(command)];
        assert_eq!(click(&drawing, right - number * 48.0, ROW), action);
    }
}

fn playing(queue: &Queue) -> View<'_> {
    View {
        page: Page::Sound,
        queue: Some(queue),
        ..VIDEO
    }
}

#[test]
fn songs_can_be_chosen_from_the_list() {
    let queue = album(1200);
    let drawing = open(&playing(&queue));
    let play = |number| Action::Run(Command::PlayEntry(number));
    // Below the title, in rows of 52.
    let (x, row) = (1000.0, |i: usize| 48.0 + 40.0 + 52.0 * i as f64 + 26.0);
    assert_eq!(click(&drawing, x, row(0)), [play(1)]);
    assert_eq!(click(&drawing, x, row(3)), [play(4)]);
    let wheel = |x, y, steps| drawing.interface.point(Pointer::Wheel(x, y, steps));
    // One step is nearly two rows.
    wheel(x, row(3), -1.0);
    assert_eq!(click(&drawing, x, row(3)), [play(6)]);
    // Neither end hands the wheel on.
    for steps in [100.0, 1.0, -10_000.0, -1.0] {
        wheel(x, row(3), steps);
    }
    assert_eq!(drawing.interface.take_actions(), []);
    let last_row = click(&drawing, x, 720.0 - 136.0 - 10.0);
    assert_eq!(last_row, [play(1200)]);
    // Beside the list, the app decides what the wheel does.
    wheel(200.0, 300.0, -2.0);
    assert_eq!(drawing.interface.take_actions(), [Action::Wheel(-2.0)]);

    // Another song starts, and the list shows it wherever it was before.
    for number in [600, 1, 1200, 1199] {
        let mut queue = queue.clone();
        queue.go_to(number);
        drawing.interface.show(&playing(&queue), &LOOK);
        let rows = (0..10).flat_map(|i| click(&drawing, x, row(i)));
        assert!(rows.collect::<Vec<_>>().contains(&play(number)), "{number}");
    }
}

#[test]
fn music_can_be_shuffled_and_repeated() {
    let mut queue = album(3);
    let drawing = open(&playing(&queue));
    let right = SIZE.0 as f64 - LEFT - 22.0;
    for (number, command) in [(5.0, Command::Repeat), (6.0, Command::Shuffle)] {
        let action = [Action::Run(command)];
        assert_eq!(click(&drawing, right - number * 48.0, ROW), action);
    }
    // The first song has one before it if the list repeats.
    queue.go_to(1);
    drawing.interface.show(&playing(&queue), &LOOK);
    assert_eq!(click(&drawing, MIDDLE - 50.0, ROW), []);
    queue.change_repeat();
    drawing.interface.show(&playing(&queue), &LOOK);
    let action = [Action::Run(Command::Previous)];
    assert_eq!(click(&drawing, MIDDLE - 50.0, ROW), action);
}

fn adjusting(settings: &Settings) -> View<'_> {
    View {
        page: Page::Settings,
        settings: Some(settings),
        ..VIDEO
    }
}

/// Runs what the page asks for, like the app, and returns it.
fn follow(drawing: &Drawing, settings: &mut Settings) -> Vec<Action> {
    let actions = drawing.interface.take_actions();
    for action in &actions {
        if let Action::Run(Command::Set(id, value)) = action {
            settings.set(*id, *value);
        }
    }
    drawing.interface.show(&adjusting(settings), &LOOK);
    actions
}

/// The height of each name of a page at the left of the settings.
const APPEARANCE: f64 = 148.0;
const PLAYBACK: f64 = APPEARANCE + 44.0;
const KEYBOARD: f64 = APPEARANCE + 4.0 * 44.0;
const PRIVACY: f64 = APPEARANCE + 5.0 * 44.0;
const ABOUT: f64 = APPEARANCE + 6.0 * 44.0;

fn go_to(drawing: &mut Drawing, page: f64) {
    assert_eq!(click(drawing, 80.0, page), []);
    drawing
        .interface
        .show(&adjusting(&Settings::default()), &LOOK);
    drawing.draw();
}

fn past_the_pages(drawing: &Drawing) {
    for _ in 0..7 {
        drawing.interface.move_focus(false);
    }
}

fn set(text: &str) -> Vec<Action> {
    let (id, value) = settings::from_text(text).unwrap();
    vec![Action::Run(Command::Set(id, value))]
}

#[test]
fn the_page_about_the_program_updates_it() {
    let mut settings = Settings::default();
    let mut drawing = open(&adjusting(&settings));
    drawing.draw();
    go_to(&mut drawing, ABOUT);
    let mut found = Vec::new();
    for y in (100..500).step_by(12) {
        for x in (640..1100).step_by(20) {
            let point = |pointer: fn(f64, f64) -> Pointer| {
                drawing.interface.point(pointer(x.into(), y.into()));
            };
            point(Pointer::Moved);
            point(Pointer::Pressed);
            point(Pointer::Released);
            found.extend(follow(&drawing, &mut settings));
        }
    }
    let check = Action::Run(Command::CheckForUpdates);
    assert!(found.contains(&check), "{found:?}");
    assert!(found.contains(&set("auto-update=on")[0]), "{found:?}");
}

#[test]
fn settings_change_with_the_pointer() {
    let mut settings = *SETTINGS;
    let mut drawing = open(&adjusting(&settings));
    drawing.draw();
    // Everything that a click anywhere at the right of the rows does, on every page of settings.
    let mut found = Vec::new();
    for page in [APPEARANCE, PLAYBACK] {
        go_to(&mut drawing, page);
        for y in (100..700).step_by(20) {
            for x in (640..1100).step_by(20) {
                let point = |pointer: fn(f64, f64) -> Pointer| {
                    drawing.interface.point(pointer(x.into(), y.into()));
                };
                point(Pointer::Moved);
                point(Pointer::Pressed);
                point(Pointer::Released);
                found.extend(follow(&drawing, &mut settings));
            }
        }
    }
    for text in [
        "theme=light",
        "theme=dark",
        "theme=system",
        "full-screen=off",
        "full-screen=on",
        "next-video=on",
        "remember=off",
        "skip-time=57",
        "skip-time=5",
    ] {
        assert!(found.contains(&set(text)[0]), "{text}: {found:?}");
    }
    // Above the list, only the button that closes the page, at the top left.
    let done = [Action::Run(Command::Settings)];
    assert_eq!(click(&drawing, 34.0, 42.0), done);
    assert_eq!(click(&drawing, 300.0, 46.0), []);
}

#[test]
fn settings_change_with_the_keyboard() {
    let mut settings = *SETTINGS;
    let drawing = open(&adjusting(&settings));
    let interface = &drawing.interface;
    let write = |text: &str| interface.write(Typed::Text(text.into()));
    // The search has the keyboard at first.
    write("a and d juxx");
    interface.write(Typed::Backspace);
    interface.write(Typed::Backspace);
    write("m");
    assert_eq!(follow(&drawing, &mut settings), []);
    // Done, then back to the usual value, then the number itself.
    interface.move_focus(false);
    write(" ");
    let done = [Action::Run(Command::Settings)];
    assert_eq!(follow(&drawing, &mut settings), done);
    past_the_pages(&drawing);
    interface.move_focus(false);
    interface.move_focus(false);
    // The row stays the same while its value changes, so it keeps the keyboard.
    for number in 11..=13 {
        interface.write(Typed::Right);
        let expected = set(&format!("skip-time={number}"));
        assert_eq!(follow(&drawing, &mut settings), expected);
    }
    interface.write(Typed::Left);
    assert_eq!(follow(&drawing, &mut settings), set("skip-time=12"));
    interface.move_focus(true);
    interface.press_focused();
    assert_eq!(follow(&drawing, &mut settings), set("skip-time=5"));
}

#[test]
fn a_language_can_be_chosen() {
    let mut settings = Settings::default();
    let mut drawing = open(&adjusting(&settings));
    let interface = &drawing.interface;
    interface.write(Typed::Text("subtitles language".into()));
    follow(&drawing, &mut settings);
    // Done, the pages, and the button that opens the list.
    interface.move_focus(false);
    past_the_pages(&drawing);
    interface.move_focus(false);
    interface.press_focused();
    assert_eq!(follow(&drawing, &mut settings), []);
    // Any, Arabic, Basque.
    for _ in 0..3 {
        interface.move_focus(false);
    }
    interface.press_focused();
    let basque = set("subtitle-language=eu");
    assert_eq!(follow(&drawing, &mut settings), basque);
    // The page starts from the beginning when it opens again.
    for view in [VIDEO, adjusting(&settings)] {
        drawing.interface.show(&view, &LOOK);
        drawing.draw();
    }
    let interface = &drawing.interface;
    interface.move_focus(false);
    past_the_pages(&drawing);
    interface.move_focus(false);
    interface.press_focused();
    assert_eq!(follow(&drawing, &mut settings), set("theme=system"));
}

#[test]
fn the_settings_scroll_to_what_has_the_keyboard() {
    let settings = Settings::default();
    let mut drawing = open(&adjusting(&settings));
    go_to(&mut drawing, KEYBOARD);
    // The button that was clicked has no frame, and the search gets the keyboard again.
    let top = drawing.pixels();
    // Backwards from the search is the last button, far below the window.
    drawing.interface.move_focus(true);
    assert!(drawing.draw());
    let blue = |pixels: &[u8]| {
        // The frame around it has the colour of the accent, and nothing else down there does.
        let rows = pixels.chunks(SIZE.0 as usize * 4).skip(664);
        rows.flat_map(|row| row.chunks(4))
            .filter(|pixel| pixel[0] < 110 && pixel[1] > 190 && pixel[2] > 240)
            .count()
    };
    assert_eq!(blue(&top), 0);
    assert!(blue(&drawing.pixels()) > 50);
    // The wheel moves the list, and nobody else hears of it.
    drawing.interface.point(Pointer::Wheel(640.0, 400.0, 50.0));
    assert_eq!(drawing.interface.take_actions(), []);
}

#[test]
fn a_picture_can_be_zoomed_moved_and_turned() {
    let enlarged = View {
        zoom: Some(Zoom {
            scale: 1.25,
            fits: false,
            part: 0.5,
            ..PICTURE.zoom.unwrap()
        }),
        ..PICTURE.clone()
    };
    let drawing = open(&enlarged);
    let mut found = Vec::new();
    // Past the buttons of the folder.
    for _ in 0..10 {
        drawing.interface.move_focus(false);
        drawing.interface.press_focused();
        found.extend(drawing.interface.take_actions());
    }
    let expected = [
        Command::Previous,
        Command::Next,
        Command::ZoomBy(1.0 / ZOOM_STEP),
        Command::ZoomBy(ZOOM_STEP),
        Command::Fit,
        Command::Rotate(1),
        Command::Edit,
        Command::ChooseFile,
        Command::Settings,
        Command::FullScreen,
    ];
    assert_eq!(found, expected.map(Action::Run));

    // Pulled in two steps. The pointer alone does nothing.
    let point = |pointer| drawing.interface.point(pointer);
    point(Pointer::Moved(600.0, 300.0));
    point(Pointer::Moved(640.0, 300.0));
    assert_eq!(drawing.interface.take_actions(), []);
    point(Pointer::Pressed(640.0, 300.0));
    point(Pointer::Moved(650.0, 295.0));
    point(Pointer::Moved(700.0, 295.0));
    point(Pointer::Released(700.0, 295.0));
    let found = drawing.interface.take_actions();
    assert_eq!(found, [Action::Move(10.0, -5.0), Action::Move(50.0, 0.0)]);

    // The whole picture is visible, so it can't get smaller.
    drawing.interface.show(&PICTURE, &LOOK);
    let mut found = Vec::new();
    for x in (SIZE.0 / 4..SIZE.0).step_by(20) {
        found.extend(click(&drawing, x.into(), ROW));
    }
    let has = |action: &Action| found.contains(action);
    assert!(has(&Action::Run(Command::ZoomTo(1.0))));
    assert!(!has(&Action::Run(Command::ZoomBy(1.0 / ZOOM_STEP))));
    let places = found.iter().filter_map(|action| match action {
        Action::Zoom(part) => Some(*part),
        _ => None,
    });
    let places: Vec<f64> = places.collect();
    assert!(places.len() > 6 && places.is_sorted(), "{places:?}");
}

/// The middle of the strip of pictures, and of its places beside the open one.
const STRIP: f64 = SIZE.1 as f64 - 140.0;

fn place(slot: i32) -> f64 {
    SIZE.0 as f64 / 2.0 + 92.0 * f64::from(slot) + 14.0 * f64::from(slot.signum())
}

#[test]
fn a_click_on_a_thumbnail_opens_its_file() {
    let drawing = open(&PICTURE);
    // The seventh of 48 is open, and has four on each side.
    for (slot, number) in [(-4, 3), (-1, 6), (1, 8), (4, 11)] {
        let found = click(&drawing, place(slot), STRIP);
        assert_eq!(found, [Action::Run(Command::PlayEntry(number))], "{slot}");
    }
    // The open one is there already, and between the places nothing happens, not even twice.
    for x in [place(0), place(0), place(1) + 46.0, place(1) + 46.0] {
        assert_eq!(click(&drawing, x, STRIP), []);
    }
    // A hand only where a click does something.
    let at = |x| {
        drawing.interface.point(Pointer::Moved(x, STRIP));
        drawing.interface.cursor()
    };
    assert_eq!(at(place(2)), Cursor::Hand);
    assert_eq!(at(place(0)), Cursor::Arrow);
}

#[test]
fn places_without_a_file_do_nothing() {
    let first = strip(2, 48, 4);
    let drawing = open(&View {
        strip: &first,
        ..PICTURE.clone()
    });
    for slot in [-4, -2] {
        assert_eq!(click(&drawing, place(slot), STRIP), []);
    }
    let found = click(&drawing, place(-1), STRIP);
    assert_eq!(found, [Action::Run(Command::PlayEntry(1))]);
    // Without a strip, its place is part of the picture.
    drawing.interface.show(
        &View {
            strip: &[],
            ..PICTURE.clone()
        },
        &LOOK,
    );
    assert_eq!(click(&drawing, place(-1), STRIP), []);
}

#[test]
fn the_wheel_scrolls_the_strip_and_zooms_elsewhere() {
    let drawing = open(&PICTURE);
    let wheel = |x, y| {
        drawing.interface.point(Pointer::Wheel(x, y, -1.0));
        drawing.interface.take_actions()
    };
    for x in [place(0), place(3), place(3) + 46.0, 220.0] {
        assert_eq!(wheel(x, STRIP), [Action::Scroll(-1.0)], "{x}");
    }
    assert_eq!(wheel(640.0, 300.0), [Action::Wheel(-1.0)]);
    // Nobody sees a hidden strip, so there the wheel means the picture.
    drawing.interface.show(
        &View {
            awake: false,
            ..PICTURE.clone()
        },
        &LOOK,
    );
    assert_eq!(wheel(place(3), STRIP), [Action::Wheel(-1.0)]);
}

#[test]
fn the_keyboard_reaches_the_thumbnails_and_stays_with_the_file() {
    let drawing = open(&PICTURE);
    let next = || {
        drawing.interface.move_focus(false);
        drawing.interface.press_focused();
        drawing.interface.take_actions()
    };
    let play = |number| [Action::Run(Command::PlayEntry(number))];
    // After the buttons. A picture that fits can't get smaller, so there are nine.
    let buttons: Vec<_> = (0..9).flat_map(|_| next()).collect();
    assert_eq!(buttons.last(), Some(&Action::Run(Command::FullScreen)));
    for number in 3..=6 {
        assert_eq!(next(), play(number));
    }
    assert_eq!(next(), [], "the open one");
    assert_eq!(next(), play(8));
    assert_eq!(next(), play(9));
    // That file opens, and the strip moves along. The keyboard stays on it, so pressing it again
    // does nothing, and the next one is the one after it.
    let moved = strip(9, 48, 4);
    drawing.interface.show(
        &View {
            strip: &moved,
            ..PICTURE.clone()
        },
        &LOOK,
    );
    drawing.interface.press_focused();
    assert_eq!(drawing.interface.take_actions(), []);
    assert_eq!(next(), play(10));
    // And back the other way, with the same file under the keyboard.
    let moved = strip(7, 48, 4);
    drawing.interface.show(
        &View {
            strip: &moved,
            ..PICTURE.clone()
        },
        &LOOK,
    );
    drawing.interface.press_focused();
    assert_eq!(drawing.interface.take_actions(), play(10));
}

/// The first and last row where the picture is at least this red, green and blue.
fn rows(drawing: &mut Drawing, color: [u8; 3]) -> Option<(usize, usize)> {
    drawing.draw();
    let pixels = drawing.pixels();
    let is_it = |pixel: &[u8]| {
        pixel
            .iter()
            .zip(color)
            .all(|(value, least)| *value >= least)
    };
    let mut found = pixels
        .chunks(SIZE.0 as usize * 4)
        .enumerate()
        // Below the button at the top left, which is white too.
        .skip(SIZE.1 as usize / 8)
        .filter(|(_, row)| row.chunks(4).any(is_it))
        .map(|(row, _)| row);
    let first = found.next()?;
    Some((first, found.next_back().unwrap_or(first)))
}

#[test]
fn subtitles_stay_above_the_controls() {
    let hidden = View {
        awake: false,
        subtitles: &WORDS[..1],
        ..VIDEO
    };
    const WHITE: [u8; 3] = [250; 3];
    let height = SIZE.1 as usize;
    let mut drawing = open(&hidden);
    assert!(!drawing.interface.is_invisible());
    let (first, last) = rows(&mut drawing, WHITE).unwrap();
    assert!(first > height * 3 / 4 && last < height * 95 / 100);
    let awake = View {
        awake: true,
        ..hidden.clone()
    };
    drawing.interface.show(&awake, &LOOK);
    assert!(rows(&mut drawing, WHITE).unwrap().0 < first - 50);
    // The picture under them can still be clicked twice.
    let (x, y) = (SIZE.0 as f64 / 2.0, height as f64 - 160.0);
    click(&drawing, x, y);
    let action = [Action::Run(Command::FullScreen)];
    assert_eq!(click(&drawing, x, y), action);
    let gone = View {
        subtitles: &[],
        ..hidden
    };
    drawing.interface.show(&gone, &LOOK);
    assert_eq!(rows(&mut drawing, WHITE), None);
    assert!(drawing.interface.is_invisible());
}

#[test]
fn drawn_subtitles_lie_where_the_disc_puts_them() {
    let mut drawing = open(&View {
        awake: false,
        subtitles: &BOX,
        ..VIDEO
    });
    // The picture of the disc is 576 high, the window 720. The box goes from 480 to 528.
    let (first, last) = rows(&mut drawing, [250, 0, 0]).unwrap();
    assert!(first.abs_diff(600) <= 1 && last.abs_diff(659) <= 1);
}

#[test]
fn hidden_controls_leave_the_picture_untouched() {
    let mut drawing = open(&View {
        awake: false,
        ..VIDEO
    });
    drawing.draw();
    assert!(drawing.pixels().iter().all(|value| *value == 0));
}

#[test]
fn controls_fade_if_things_may_move() {
    let mut drawing = Drawing::open(SIZE, 1.0);
    let look = Look::default();
    drawing.interface.show(&VIDEO, &look);
    drawing.draw();
    let asleep = View {
        awake: false,
        ..VIDEO
    };
    drawing.interface.show(&asleep, &look);
    assert!(!drawing.interface.is_invisible());
    std::thread::sleep(Duration::from_millis(250));
    drawing.draw();
    assert!(drawing.interface.is_invisible());
}

/// Both looks, and a window at every size and scale people use.
#[test]
fn every_page_shows_something() {
    let sizes = [(1280, 720, 1.0), (480, 300, 1.0), (2560, 1440, 2.0)];
    for (width, height, scale) in sizes {
        // Each thread can have only one interface.
        let check = move || {
            let mut drawing = Drawing::open((width, height), scale);
            for (view, dark) in views().iter().flat_map(|v| [(v, true), (v, false)]) {
                drawing.interface.show(view, &Look { dark, ..LOOK });
                drawing.draw();
                let pixels = drawing.pixels();
                assert_eq!(pixels.len(), (width * height * 4) as usize);
                let is_empty = pixels.chunks(4).all(|pixel| pixel == &pixels[..4]);
                assert!(!is_empty, "{:?} at {width} by {height}", view.page);
                // Pages without a picture hide what lies behind them.
                let covers = !matches!(view.page, Page::Video | Page::Picture);
                assert_eq!(pixels.chunks(4).all(|pixel| pixel[3] == 255), covers);
            }
        };
        std::thread::spawn(check).join().unwrap();
    }
}

/// A lost GPU takes the interface with it.
#[test]
fn the_interface_can_be_opened_again() {
    for _ in 0..2 {
        let draw = || open(&VIDEO).draw();
        assert!(std::thread::spawn(draw).join().unwrap());
    }
}

/// If this fails, run `cargo run -p medium-ui --example record-shaders`.
#[test]
fn every_shader_is_built_in() {
    let mut drawing = open(&VIDEO);
    for view in views() {
        drawing.interface.show(&view, &LOOK);
        drawing.draw();
    }
    assert_eq!(compiled_shaders(), 0);
}

#[test]
fn a_new_name_is_typed_into_the_box() {
    let asking = View {
        renaming: Some("Old name"),
        ..*PICTURE
    };
    let drawing = open(&asking);
    let interface = &drawing.interface;
    let named = |name: &str| [Action::Run(Command::RenameTo(name.into()))];
    // All of the old name is selected, so typing replaces it.
    interface.write(Typed::Text("New".into()));
    interface.press_focused();
    assert_eq!(interface.take_actions(), named("New"));
    // Opened again, it starts with the old name.
    interface.show(&PICTURE, &LOOK);
    interface.draw().unwrap();
    interface.show(&asking, &LOOK);
    interface.draw().unwrap();
    interface.press_focused();
    assert_eq!(interface.take_actions(), named("Old name"));
}

#[test]
fn the_panel_with_details_stays_while_the_controls_hide() {
    let lines = [
        ("Camera", "Canon EOS R6".to_string()),
        ("Size", "6000 × 4000 pixels".to_string()),
    ];
    let asleep = View {
        awake: false,
        ..PICTURE.clone()
    };
    let mut drawing = open(&asleep);
    drawing.draw();
    assert!(drawing.interface.is_invisible());
    let with_details = View {
        details: &lines,
        ..asleep.clone()
    };
    drawing.interface.show(&with_details, &LOOK);
    drawing.draw();
    assert!(!drawing.interface.is_invisible());
    // A double click on it does not fill the screen.
    assert_eq!(click(&drawing, 1000.0, 50.0), []);
    assert_eq!(click(&drawing, 1000.0, 50.0), []);
    drawing.interface.show(&asleep, &LOOK);
    drawing.draw();
    assert!(drawing.interface.is_invisible());
}

#[test]
fn a_faded_picture_is_black_also_while_the_controls_hide() {
    let asleep = View {
        awake: false,
        ..PICTURE.clone()
    };
    let faded = View {
        faded: true,
        ..asleep.clone()
    };
    let without_motion = Look {
        motion: false,
        ..LOOK
    };
    let mut drawing = open(&asleep);
    drawing.interface.show(&faded, &without_motion);
    drawing.draw();
    assert!(!drawing.interface.is_invisible());
    assert_eq!(drawing.pixels()[..4], [0, 0, 0, 255]);
    drawing.interface.show(&asleep, &without_motion);
    drawing.draw();
    assert!(drawing.interface.is_invisible());
}

#[test]
fn the_panel_with_details_also_opens_over_video_and_music() {
    let lines = [("Video", "H.264".to_string())];
    let mut drawing = open(&PICTURE);
    for page in [Page::Video, Page::Sound] {
        let plain = View {
            page,
            awake: false,
            ..PICTURE.clone()
        };
        drawing.interface.show(&plain, &LOOK);
        drawing.draw();
        let without = drawing.pixels();
        let with_details = View {
            details: &lines,
            ..plain.clone()
        };
        drawing.interface.show(&with_details, &LOOK);
        drawing.draw();
        assert!(!drawing.interface.is_invisible());
        assert!(drawing.pixels() != without, "{page:?}");
    }
}

#[test]
fn the_palette_finds_commands_and_files_and_runs_them() {
    let palette = Palette {
        files: [(PathBuf::from("/films/Subway ride.mp4"), Kind::Video)].into(),
    };
    let view = View {
        palette: Some(&palette),
        ..VIDEO
    };
    let mut drawing = open(&view);
    drawing.draw();
    let found = |drawing: &mut Drawing, typed: &[Typed]| {
        for typed in typed {
            drawing.interface.write(typed.clone());
        }
        // What was typed changes the list, and the list is drawn.
        drawing.interface.show(&view, &LOOK);
        drawing.draw();
        drawing.interface.press_focused();
        drawing.interface.take_actions()
    };
    let text = |text: &str| Typed::Text(text.into());
    let run = |command| [Action::Run(command)];
    let typed = [text("s"), text("u"), text("b")];
    assert_eq!(found(&mut drawing, &typed), run(Command::NextSubtitles));
    assert_eq!(
        found(&mut drawing, &[Typed::Down]),
        run(Command::ShiftSubtitles(-0.1))
    );
    // The recent file comes after the commands.
    let open_file = run(Command::Open("/films/Subway ride.mp4".into()));
    let downs = vec![Typed::Down; 20];
    assert_eq!(found(&mut drawing, &downs), open_file);
    assert_eq!(found(&mut drawing, &[text("zzz")]), []);
    // A click beside the box closes it.
    assert_eq!(click(&drawing, 20.0, 700.0), run(Command::Palette));
}

#[test]
fn keys_are_changed_on_their_page_and_shown_everywhere() {
    let settings = Settings::default();
    let mut keyboard = Keyboard::default();
    let mut drawing = open(&adjusting(&settings));
    go_to(&mut drawing, KEYBOARD);
    // Only the commands with these words are left.
    drawing.interface.write(Typed::Text("mute".into()));
    drawing.interface.show(&adjusting(&settings), &LOOK);
    drawing.draw();
    // Done, the pages, and the button that changes the keys.
    drawing.interface.move_focus(false);
    past_the_pages(&drawing);
    drawing.interface.move_focus(false);
    drawing.interface.press_focused();
    let change = [Action::Run(Command::ChangeKeys(Some("Mute")))];
    assert_eq!(drawing.interface.take_actions(), change);

    // Another command has the keys that were pressed, so there is a button that takes them.
    let pressed = Shortcut::pressed(false, false, Key::Letter('d'));
    keyboard.waiting = Some("Mute");
    keyboard.clash = Some(pressed);
    let view = View {
        keyboard: &keyboard,
        ..adjusting(&settings)
    };
    drawing.interface.show(&view, &LOOK);
    drawing.draw();
    drawing.interface.move_focus(false);
    drawing.interface.press_focused();
    let take = [Action::Run(Command::AssignKeys("Mute", pressed))];
    assert_eq!(drawing.interface.take_actions(), take);
}

#[test]
fn the_page_for_many_files_is_reached_by_keyboard() {
    let editor = Editor {
        panel: Panel::Batch,
        ..Editor::default()
    };
    let view = View {
        page: Page::Start,
        editor: Some(&editor),
        ..VIDEO
    };
    let drawing = open(&view);
    let mut found = Vec::new();
    // Enough to go round all of them, also those behind the page.
    for _ in 0..80 {
        drawing.interface.move_focus(false);
        drawing.interface.press_focused();
        found.extend(drawing.interface.take_actions());
    }
    for edit in [Edit::AddFiles, Edit::AddFolder, Edit::ChooseFolder] {
        assert!(found.contains(&Action::Edit(edit.clone())), "{edit:?}");
    }
}
