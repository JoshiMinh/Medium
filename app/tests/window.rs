// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Runs the real program. The window stays off the desktop, and the program reports an error if
//! it ever gets focus.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::process::{Command, Output};
use std::sync::{Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use test_media::Recipe;
use test_media::captions;
use test_media::subtitles::{SRT, STYLED, WITH_SUBTITLES, styled_file, with_subtitles};

#[path = "window/playing.rs"]
mod playing;
#[path = "window/slideshow.rs"]
mod slideshow;

const PROGRAM: &str = env!("CARGO_BIN_EXE_medium");

fn repository(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(path)
}

/// How many more programs may start. With one for every test, starting the GPU takes seconds
/// instead of a third of a second, and the times given to `--at` pass before anything plays.
static FREE: Mutex<u32> = Mutex::new(4);
static ONE_ENDED: Condvar = Condvar::new();

fn run(arguments: &[&str]) -> Output {
    run_in(arguments, None)
}

/// Lets the program look for libraries only in this folder, if one is given.
fn run_in(arguments: &[&str], libraries: Option<&Path>) -> Output {
    let free = FREE.lock().unwrap();
    *ONE_ENDED.wait_while(free, |free| *free == 0).unwrap() -= 1;
    let mut program = Command::new(PROGRAM);
    if let Some(folder) = libraries {
        program.env("PATH", folder);
    }
    let child = program
        // A later --exit-after replaces this one.
        .args(["--background", "--exit-after", "30"])
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let output = finish(child.expect("start the program"), arguments);
    *FREE.lock().unwrap() += 1;
    ONE_ENDED.notify_one();
    output.unwrap_or_else(|problem| panic!("{problem}"))
}

/// No run takes this long unless it hangs.
const MOST_TIME: Duration = Duration::from_secs(180);

/// Waits for the program to end, and stops it if it takes too long.
fn finish(mut child: Child, arguments: &[&str]) -> Result<Output, String> {
    // Read on the side, or a program that says much would wait for room.
    let out = read_all(child.stdout.take());
    let errors = read_all(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(status);
        }
        if started.elapsed() > MOST_TIME {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (stdout, stderr) = (out.join().unwrap(), errors.join().unwrap());
    match status {
        Some(status) => Ok(Output {
            status,
            stdout,
            stderr,
        }),
        None => Err(format!(
            "still running after {MOST_TIME:?} with {arguments:?}\n{}\n{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        )),
    }
}

fn read_all(pipe: Option<impl Read + Send + 'static>) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut all = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut all);
        }
        all
    })
}

/// Plays a whole file and returns what the program printed.
fn play(recipe: &Recipe) -> String {
    play_with(recipe, &["--exit-at-end"])
}

fn play_with(recipe: &Recipe, options: &[&str]) -> String {
    let file = recipe.file().expect("make the test file");
    let output = run(&[&[file.to_str().unwrap(), "--stats"], options].concat());
    println!("{}", String::from_utf8_lossy(&output.stderr));
    let text = assert_clean(&output);
    println!("{text}");
    text
}

fn number(text: &str, name: &str) -> f64 {
    test_media::number(text, name).expect(name)
}

fn assert_clean(output: &Output) -> String {
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}: {errors}", output.status);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn opens_and_closes_without_taking_focus() {
    assert_eq!(assert_clean(&run(&["--exit-after", "1"])), "");
}

#[test]
fn names_the_format_of_a_file() {
    let logo = repository("assets/medium.png");
    let text = assert_clean(&run(&[logo.to_str().unwrap(), "--exit-after", "1"]));
    assert_eq!(text.trim(), "format: PNG (Picture)");
}

#[test]
fn shows_every_kind_of_picture() {
    let others = [test_media::ICON, test_media::AVIF];
    for recipe in test_media::STILLS.iter().chain(&others) {
        let text = play(recipe);
        assert_eq!(number(&text, "shown"), 1.0, "{}", recipe.name);
    }
    let logo = repository("assets/logo.svg");
    let options = [logo.to_str().unwrap(), "--stats", "--exit-after", "1.5"];
    assert_eq!(number(&assert_clean(&run(&options)), "shown"), 1.0);
}

#[test]
fn moving_pictures_repeat_until_paused() {
    let pause = ["--at", "3", PAUSE, "--exit-after", "4"];
    let others = [test_media::MOVING_AVIF];
    for recipe in test_media::MOVING.iter().chain(&others) {
        let text = play_with(recipe, &pause);
        let (shown, position) = (number(&text, "shown"), number(&text, "position"));
        // Five images a second, and one repetition takes a second.
        // The pause is asked for at 3 s, and may be a little late.
        assert!(position > 1.5 && position < 3.1, "{}", recipe.name);
        assert!((shown - position * 5.0).abs() < 1.5, "{}", recipe.name);
    }
}

#[test]
fn a_picture_replaces_a_video_and_the_other_way_round() {
    let open = |recipe: &Recipe| format!("Open={}", recipe.file().unwrap().display());
    let picture = open(&test_media::STILLS[0]);
    let video = open(&test_media::SEEKING[0]);
    let text = play_with(
        &test_media::H264,
        &["--at", "2", &picture, "--exit-after", "3"],
    );
    assert_eq!(
        (number(&text, "picture"), number(&text, "position")),
        (0.0, 0.0)
    );
    let both = [
        "--at",
        "2",
        &picture,
        "--at",
        "2.5",
        &video,
        "--exit-after",
        "8",
    ];
    let text = play_with(&test_media::H264, &both);
    assert_eq!(number(&text, "picture"), 3.96);
}

/// Opens a file, runs commands every half second, and returns what the program printed.
fn browse(file: &Path, commands: &[&str]) -> String {
    let time = |i: usize| (1.0 + i as f64 * 0.5).to_string();
    let mut options = vec![file.to_string_lossy().into_owned(), "--stats".into()];
    for (i, command) in commands.iter().enumerate() {
        options.extend(["--at".into(), time(i), command.to_string()]);
    }
    options.extend(["--exit-after".into(), time(commands.len() + 1)]);
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    let text = assert_clean(&run(&options));
    println!("{commands:?}: {text}");
    text
}

#[test]
fn goes_through_the_files_of_a_folder() {
    let [png, jpeg, ..] = &test_media::STILLS;
    let files = [
        ("1.png", png),
        ("2.mp4", &test_media::SEEKING[0]),
        ("10.jpg", jpeg),
        ("3 song.flac", &test_media::FLAC),
    ];
    let folder = test_media::folder("mixed", &files).unwrap();
    let (first, last) = (folder.join("1.png"), folder.join("10.jpg"));
    for (file, commands, place, page) in [
        (&first, &[][..], "1 of 3", "Picture"),
        (&first, &["Next"], "2 of 3", "Video"),
        (&first, &["Next", "Next"], "3 of 3", "Picture"),
        // Both ends stop.
        (&first, &["Previous"], "1 of 3", "Picture"),
        (&last, &["Next", "Previous"], "2 of 3", "Video"),
        // The arrow keys: a picture has no time to skip, a video has.
        (&last, &["Back", "Back"], "2 of 3", "Video"),
    ] {
        let text = browse(file, commands);
        assert_eq!((value(&text, "file"), value(&text, "page")), (place, page));
    }
}

#[test]
fn a_broken_file_does_not_end_the_way_through_a_folder() {
    let png = &test_media::STILLS[0];
    let folder = test_media::folder("broken", &[("1.png", png), ("3.png", png)]).unwrap();
    std::fs::write(folder.join("2.png"), b"\x89PNG\r\n\x1A\n and then nothing").unwrap();
    let first = folder.join("1.png");
    let text = browse(&first, &["Next"]);
    assert_eq!(
        (value(&text, "file"), value(&text, "page")),
        ("2 of 3", "Problem")
    );
    let text = browse(&first, &["Next", "Forward"]);
    assert_eq!(
        (value(&text, "file"), value(&text, "page")),
        ("3 of 3", "Picture")
    );
}

#[test]
fn going_through_a_folder_quickly_ends_at_the_right_file() {
    let png = &test_media::STILLS[0];
    let names: Vec<String> = (1..=12).map(|i| format!("{i}.png")).collect();
    let files: Vec<_> = names.iter().map(|name| (name.as_str(), png)).collect();
    let folder = test_media::folder("many", &files).unwrap();
    let file = folder.join("1.png");
    let mut options = vec![file.to_str().unwrap(), "--stats", "--exit-after", "2"];
    for command in [&["Next"; 9][..], &["Previous"; 3]].concat() {
        options.extend(["--at", "1", command]);
    }
    let text = assert_clean(&run(&options));
    assert_eq!(value(&text, "file"), "7 of 12");
    assert_eq!(value(&text, "page"), "Picture");
}

#[test]
fn a_strip_shows_the_files_beside_a_picture() {
    let [png, jpeg, ..] = &test_media::STILLS;
    let files = [
        ("1.png", png),
        ("2.jpg", jpeg),
        ("3.mp4", &test_media::SEEKING[0]),
    ];
    let folder = test_media::folder("strip", &files).unwrap();
    std::fs::write(folder.join("4.png"), b"\x89PNG\r\n\x1A\n and then nothing").unwrap();
    let first = folder.join("1.png");
    // The video has no thumbnail, and the broken file keeps a plain place.
    let all = "9 places, 4 files from 1, 2 pictures, ";
    for commands in [&[][..], &["Play entry=2"], &["Thumbnails", "Thumbnails"]] {
        let text = browse(&first, commands);
        let strip = value(&text, "filmstrip");
        assert!(strip.starts_with(all), "{commands:?}: {strip}");
        assert_ne!(value(&text, "filmstrip filled"), "-", "{commands:?}");
    }
    let text = browse(&first, &["Thumbnails"]);
    assert_eq!(value(&text, "filmstrip"), "-");
    assert_eq!(value(&text, "note"), "Thumbnails: off");
    let file = first.to_str().unwrap();
    let off = [
        file,
        "--stats",
        "--set",
        "thumbnails=off",
        "--exit-after",
        "1",
    ];
    assert_eq!(value(&assert_clean(&run(&off)), "filmstrip"), "-");
    // A video and a file on its own have none.
    let alone = test_media::folder("one picture", &[("1.png", png)]).unwrap();
    for file in [folder.join("3.mp4"), alone.join("1.png")] {
        assert_eq!(value(&browse(&file, &[]), "filmstrip"), "-", "{file:?}");
    }
}

#[test]
fn music_goes_on_with_the_next_song() {
    let song = &test_media::FLAC;
    let folder = test_media::folder("songs", &[("1.flac", song), ("2.flac", song)]).unwrap();
    let file = folder.join("1.flac");
    let options = [file.to_str().unwrap(), "--stats", "--exit-after", "4.5"];
    let text = assert_clean(&run(&options));
    assert_eq!(value(&text, "file"), "2 of 2");
    let position = number(&text, "position");
    assert!(position > 0.2 && position < 2.5, "{position}");
}

/// Writes a playlist into a folder with three tones of three seconds, and returns its path.
fn playlist(name: &str, text: &str) -> PathBuf {
    let song = &test_media::FLAC;
    let songs = ["1.flac", "2.flac", "3.flac"].map(|name| (name, song));
    // The name keeps it apart from the folders of other tests.
    let folder = test_media::folder(&format!("playlist {name}"), &songs).unwrap();
    std::fs::write(folder.join("broken.flac"), "no sound").unwrap();
    let file = folder.join(name);
    std::fs::write(&file, text).unwrap();
    file
}

fn values<'a, const N: usize>(text: &'a str, names: [&str; N]) -> [&'a str; N] {
    names.map(|name| value(text, name))
}

const LISTED: [&str; 4] = ["name", "file", "playlist", "page"];

#[test]
fn a_playlist_plays_in_its_own_order() {
    let list = "#EXTM3U\n#PLAYLIST:Tones\n#EXTINF:3,Third\n3.flac\nhttp://localhost/no\n\
                1.flac\n#EXTINF:3,Second\n2.flac\n";
    let file = playlist("tones.m3u8", list);
    let text = browse(&file, &[]);
    assert_eq!(values(&text, LISTED), ["Third", "1 of 3", "Tones", "Sound"]);
    assert_eq!(value(&text, "note"), "Left out 1 internet address");
    let text = browse(&file, &["Next"]);
    assert_eq!(
        values(&text, LISTED),
        ["1.flac", "2 of 3", "Tones", "Sound"]
    );
    let text = browse(&file, &["Next", "Previous", "Previous"]);
    assert_eq!(value(&text, "name"), "Third");
    // Numbers that don't exist change nothing.
    let play = ["Play entry=3", "Play entry=4", "Play entry=0"];
    assert_eq!(value(&browse(&file, &play), "name"), "Second");
    // Another file of the same folder leaves the playlist.
    let other = format!("Open={}", file.with_file_name("broken.flac").display());
    let output = run(&[
        file.to_str().unwrap(),
        "--stats",
        "--at",
        "1",
        &other,
        "--exit-after",
        "2",
    ]);
    let text = assert_clean(&output);
    assert_eq!(values(&text, ["playlist", "page"]), ["", "Problem"]);
}

#[test]
fn a_playlist_goes_on_by_itself_and_passes_over_what_is_missing() {
    let list = "[playlist]\nFile1=gone.flac\nFile2=1.flac\nFile3=broken.flac\nFile4=2.flac\n";
    let file = playlist("gaps.pls", list);
    let options = [file.to_str().unwrap(), "--stats", "--exit-after", "5"];
    let output = run(&options);
    let text = assert_clean(&output);
    assert_eq!(values(&text, LISTED), ["2.flac", "4 of 4", "gaps", "Sound"]);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains("passed over gone.flac: the file does not exist"));
    assert!(errors.contains("passed over broken.flac"), "{errors}");
    // Someone who asks for the broken one wants to know what is wrong.
    let text = browse(&file, &["Next"]);
    assert_eq!(values(&text, ["file", "page"]), ["3 of 4", "Problem"]);
}

#[test]
fn a_playlist_without_files_that_open_says_why() {
    let nothing = playlist("nothing.wpl", "<smil><body><seq></seq></body></smil>");
    let gone = playlist("gone.m3u", "a.mp3\nb.mp3\nc.mp3\n");
    for (file, problem) in [
        (&nothing, "there is nothing in this playlist"),
        (&gone, "the file does not exist"),
    ] {
        let output = run(&[file.to_str().unwrap(), "--stats", "--exit-after", "1"]);
        assert_eq!(value(&assert_clean(&output), "page"), "Problem");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(errors.contains(problem), "{errors}");
    }
    // Even if the list repeats, this comes to an end.
    let songs = playlist("songs.m3u", "1.flac\n2.flac\n");
    let open = format!("Open={}", gone.display());
    let output = run(&[
        songs.to_str().unwrap(),
        "--stats",
        "--at",
        "0.5",
        "Repeat",
        "--at",
        "0.6",
        &open,
        "--exit-after",
        "2",
    ]);
    let text = assert_clean(&output);
    assert_eq!(values(&text, ["repeat", "page"]), ["All", "Problem"]);
    let errors = String::from_utf8_lossy(&output.stderr);
    // A computer without a sound device says so too.
    let passed_over = errors.lines().filter(|line| !line.starts_with("no sound:"));
    assert_eq!(passed_over.count(), 3, "{errors}");
}

/// One file with three songs of a second.
const SHEET: &str = "TITLE \"Tones\"\nFILE \"1.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"One\"\n\
                     INDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:01:00\n\
                     TRACK 03 AUDIO\nTITLE \"Three\"\nINDEX 01 00:02:00\n";

#[test]
fn the_songs_of_a_cue_sheet_follow_without_a_gap() {
    let file = playlist("sheet.cue", SHEET);
    let options = [file.to_str().unwrap(), "--stats", "--exit-after", "1.5"];
    let text = assert_clean(&run(&options));
    assert_eq!(values(&text, LISTED), ["Two", "2 of 3", "Tones", "Sound"]);
    let position = number(&text, "position");
    assert!(position > 1.0 && position < 2.0, "{position}");
    assert_eq!(value(&text, "sound gaps"), "0");
    // While paused, nothing goes on, and every time counts from the start of the song.
    let text = browse(
        &file,
        &[
            "Play or pause",
            "Play entry=2",
            "Play or pause",
            "Go to=0.5",
        ],
    );
    assert_eq!(value(&text, "name"), "Two");
    assert_eq!(number(&text, "position"), 1.5);
    let text = browse(
        &file,
        &["Play or pause", "Play entry=3", "Play or pause", "Back"],
    );
    assert_eq!(values(&text, ["name", "position"]), ["Three", "2.000 s"]);
}

#[test]
fn songs_can_be_repeated_and_shuffled() {
    let file = playlist("again.cue", SHEET);
    let play = |commands: &[&str], time: &str| {
        let timed = commands.iter().flat_map(|c| ["--at", "0.3", c]);
        let all = [file.to_str().unwrap(), "--stats", "--exit-after", time];
        assert_clean(&run(&all.into_iter().chain(timed).collect::<Vec<_>>()))
    };
    let names = ["name", "repeat"];
    // All of it takes three seconds, and one song takes one.
    let text = play(&["Repeat"], "3.6");
    assert_eq!(values(&text, names), ["One", "All"]);
    let text = play(&["Repeat", "Repeat"], "2.6");
    assert_eq!(values(&text, names), ["One", "One"]);
    assert!(number(&text, "position") < 1.0);
    let text = play(&["Repeat"; 3], "1.5");
    assert_eq!(values(&text, names), ["Two", "Off"]);
    // Whatever the order is, everything ends after three songs.
    let text = play(&["Shuffle"], "4.5");
    assert_eq!(value(&text, "shuffled"), "true");
    let (end, place) = (number(&text, "position"), value(&text, "name"));
    let expected = if place == "Two" { 2.0 } else { 3.0 };
    assert!(
        place != "One" && (end - expected).abs() < 0.1,
        "{place}: {end}"
    );
    let text = play(&["Shuffle", "Shuffle"], "1.5");
    assert_eq!(values(&text, ["shuffled", "name"]), ["false", "Two"]);
}

#[test]
fn videos_in_a_playlist_go_on() {
    let videos = [
        ("a.mp4", &test_media::SEEKING[0]),
        ("b.png", &test_media::STILLS[0]),
    ];
    let folder = test_media::folder("video list", &videos).unwrap();
    let file = folder.join("list.asx");
    let entry = |name| format!("<Entry><Ref Href=\"{name}\"/></entry>");
    std::fs::write(
        &file,
        format!("<ASX>{}{}</ASX>", entry("a.mp4"), entry("b.png")),
    )
    .unwrap();
    let skip = ["--at", "0.5", "Go to=3.5", "--exit-after", "2.5"];
    let options = [&[file.to_str().unwrap(), "--stats"][..], &skip].concat();
    let text = assert_clean(&run(&options));
    assert_eq!(values(&text, ["file", "page"]), ["2 of 2", "Picture"]);
}

/// The value a program printed after a name.
fn value<'a>(text: &'a str, name: &str) -> &'a str {
    let line = text.lines().find_map(|line| line.strip_prefix(name));
    line.and_then(|rest| rest.strip_prefix(": ")).expect(name)
}

#[test]
fn a_missing_file_does_not_stop_the_app() {
    let output = run(&["no such file.mkv", "--stats", "--exit-after", "1"]);
    assert_eq!(value(&assert_clean(&output), "page"), "Problem");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(errors.trim(), "the file does not exist");
}

/// Elsewhere the system doesn't start a program whose libraries are missing.
#[test]
fn without_ffmpeg_pictures_still_open() {
    if !PROGRAM.ends_with(".exe") {
        return;
    }
    let nowhere = repository("assets");
    let open = |recipe: &Recipe| {
        let file = recipe.file().unwrap();
        let options = [file.to_str().unwrap(), "--stats", "--exit-after", "1"];
        run_in(&options, Some(&nowhere))
    };
    let output = open(&test_media::H264);
    assert_eq!(value(&assert_clean(&output), "page"), "Problem");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains(".dll can't be loaded"), "{errors}");
    let output = open(&test_media::STILLS[0]);
    assert_eq!(value(&assert_clean(&output), "page"), "Picture");
}

#[test]
fn every_kind_of_file_has_its_page() {
    let output = run(&["--stats", "--exit-after", "1"]);
    let text = assert_clean(&output);
    assert_eq!(value(&text, "page"), "Start");
    assert!(number(&text, "interface") > 0.0);
    for (recipe, page) in [
        (&test_media::H264, "Video"),
        (&test_media::FLAC, "Sound"),
        (&test_media::STILLS[0], "Picture"),
    ] {
        let text = play_with(recipe, &["--exit-after", "1.5"]);
        assert_eq!(value(&text, "page"), page);
        assert!(number(&text, "interface") > 0.0);
    }
}

#[test]
fn the_volume_stays_within_its_limits() {
    let at = |commands: &[&str]| {
        let timed = commands.iter().flat_map(|c| ["--at", "0.5", c]);
        let all = ["--stats", "--exit-after", "1"].into_iter().chain(timed);
        let text = assert_clean(&run(&all.collect::<Vec<_>>()));
        value(&text, "volume").to_string()
    };
    assert_eq!(at(&[]), "1");
    assert_eq!(at(&["Louder"]), "1.05");
    assert_eq!(at(&["Volume=2", "Louder"]), "2");
    assert_eq!(at(&["Quieter", "Quieter"]), "0.9");
    assert_eq!(at(&["Volume=0.02", "Quieter"]), "0");
    assert_eq!(at(&["Volume=0.4", "Mute"]), "0.4, muted");
    assert_eq!(at(&["Volume=0.4", "Mute", "Louder"]), "0.45");
}

/// The background window itself doesn't change, because it would cover the screen.
#[test]
fn full_screen_goes_on_and_off() {
    for (commands, expected) in [
        (&["Full screen"][..], "true"),
        (&["Full screen", "Full screen"], "false"),
        (&["Full screen", "Leave full screen"], "false"),
        (&["Leave full screen"], "false"),
    ] {
        let timed = commands.iter().flat_map(|c| ["--at", "0.5", c]);
        let all = ["--stats", "--exit-after", "1"].into_iter().chain(timed);
        let text = assert_clean(&run(&all.collect::<Vec<_>>()));
        assert_eq!(value(&text, "full screen"), expected);
    }
}

#[test]
fn plays_every_picture_of_a_video() {
    let text = play(&test_media::H264);
    // A busy computer may drop some. The benchmark, not this test, looks for none.
    let (shown, dropped) = (number(&text, "shown"), number(&text, "dropped"));
    assert_eq!(shown + dropped, 600.0);
    assert!(dropped < 30.0, "{dropped} pictures were dropped");
}

#[test]
fn plays_sound_without_video() {
    let text = play(&test_media::FLAC);
    assert_eq!(number(&text, "sound gaps"), 0.0);
    assert!((number(&text, "position") - 3.0).abs() < 0.01);
}

const PAUSE: &str = "Play or pause";

#[test]
fn a_pause_stops_pictures_and_sound() {
    let text = play_with(
        &test_media::H264,
        &["--at", "2", PAUSE, "--exit-after", "4"],
    );
    let (picture, position) = (number(&text, "picture"), number(&text, "position"));
    assert!(position < 2.0 && position > 0.5);
    assert!((position - picture).abs() < 0.1);
    assert_eq!(number(&text, "sound gaps"), 0.0);
}

#[test]
fn playing_on_after_a_pause_loses_nothing() {
    let pauses = ["--at", "2", PAUSE, "--at", "3", PAUSE];
    let text = play_with(
        &test_media::H264,
        &[&pauses[..], &["--exit-at-end"]].concat(),
    );
    let total = number(&text, "shown") + number(&text, "dropped");
    assert_eq!((total, number(&text, "sound gaps")), (600.0, 0.0));
}

#[test]
fn a_seek_while_paused_shows_the_exact_picture() {
    let seek = ["--at", "2", PAUSE, "--at", "2.5", "Go to=3.25"];
    let text = play_with(
        &test_media::H264,
        &[&seek[..], &["--exit-after", "5"]].concat(),
    );
    assert_eq!(number(&text, "picture"), 3.25);
    assert_eq!(number(&text, "position"), 3.25);
}

#[test]
fn a_seek_while_playing_leaves_no_silence() {
    let seeks = [
        "--at", "2", "Go to=6", "--at", "2.7", "Go to=2", "--at", "3.4", "Go to=8",
    ];
    let text = play_with(
        &test_media::H264,
        &[&seeks[..], &["--exit-at-end"]].concat(),
    );
    assert_eq!(number(&text, "sound gaps"), 0.0);
    assert_eq!(number(&text, "picture"), 9.983);
}

#[test]
fn a_seek_past_the_end_shows_the_last_picture() {
    let seek = ["--at", "2", "Go to=1000", "--exit-at-end"];
    let text = play_with(&test_media::H264, &seek);
    assert_eq!(number(&text, "picture"), 9.983);
}

#[test]
fn plays_again_after_the_end() {
    let replay = [
        "--at",
        "2",
        "Go to=9.9",
        "--at",
        "4",
        PAUSE,
        "--at",
        "5",
        PAUSE,
    ];
    let text = play_with(
        &test_media::H264,
        &[&replay[..], &["--exit-after", "6"]].concat(),
    );
    let position = number(&text, "position");
    assert!(position > 0.3 && position < 1.3);
    assert!((position - number(&text, "picture")).abs() < 0.1);
}

#[test]
fn many_seeks_end_at_the_last_one() {
    let mut options = vec!["--at", "2", PAUSE];
    for time in [
        "Go to=8",
        "Forward",
        "Back",
        "Go to=1",
        "Back",
        "Forward",
        "Go to=6.5",
    ] {
        options.extend(["--at", "2.2", time]);
    }
    options.extend(["--exit-after", "5"]);
    let text = play_with(&test_media::H264, &options);
    assert_eq!(number(&text, "picture"), 6.5);
}

#[test]
fn a_higher_speed_covers_more_of_the_file() {
    let fast = ["--at", "1", "Speed=2", "--exit-after", "4"];
    let text = play_with(&test_media::H264, &fast);
    let (picture, position) = (number(&text, "picture"), number(&text, "position"));
    // At the usual speed it would not have passed 4 s.
    assert!(position > 5.0 && position < 7.2, "at {position} s");
    assert!((position - picture).abs() < 0.15, "picture at {picture} s");
}

#[test]
fn changes_of_speed_keep_sound_and_pictures_together() {
    let changes = [
        "--at",
        "1",
        "Faster",
        "--at",
        "1.5",
        "Faster",
        "--at",
        "2",
        "Speed=4",
        "--at",
        "2.5",
        "Speed=0.5",
        "--at",
        "3",
        PAUSE,
        "--at",
        "3.2",
        "Speed=1.5",
        "--at",
        "3.5",
        PAUSE,
    ];
    let text = play_with(
        &test_media::H264,
        &[&changes[..], &["--exit-after", "4.5"]].concat(),
    );
    let (picture, position) = (number(&text, "picture"), number(&text, "position"));
    assert!((position - picture).abs() < 0.15, "picture at {picture} s");
    assert!(position > 4.0 && position < 8.5, "at {position} s");
}

#[test]
fn faster_and_slower_sound_plays_to_its_end() {
    for speed in ["Speed=0.5", "Speed=4"] {
        let text = play_with(&test_media::FLAC, &["--at", "1", speed, "--exit-at-end"]);
        assert!((number(&text, "position") - 3.0).abs() < 0.01, "{speed}");
    }
}

#[test]
fn a_seek_at_another_speed_shows_the_exact_picture() {
    let seek = [
        "--at",
        "1",
        "Speed=2",
        "--at",
        "1.5",
        PAUSE,
        "--at",
        "2",
        "Go to=3.25",
    ];
    let text = play_with(
        &test_media::H264,
        &[&seek[..], &["--exit-after", "4"]].concat(),
    );
    assert_eq!(number(&text, "picture"), 3.25);
    assert_eq!(number(&text, "position"), 3.25);
}

#[test]
fn opens_another_file_while_one_plays() {
    let flac = test_media::FLAC.file().unwrap();
    let open = format!("Open={}", flac.display());
    let video = format!("Open={}", test_media::H264.file().unwrap().display());
    // The first two are replaced before they are open.
    let mut options = vec!["--exit-at-end"];
    for file in [&open, &video, &open] {
        options.extend(["--at", "2", file]);
    }
    let text = play_with(&test_media::H264, &options);
    assert!((number(&text, "position") - 3.0).abs() < 0.01);
}

/// On NVIDIA with FFmpeg 9.0 this loses the GPU while the file opens.
#[test]
fn plays_a_file_that_breaks_the_decoder() {
    if let Err(problem) = test_media::HEVC_NVIDIA.file() {
        return println!("skipped, no NVIDIA encoder: {problem}");
    }
    let text = play(&test_media::HEVC_NVIDIA);
    let (shown, dropped) = (number(&text, "shown"), number(&text, "dropped"));
    assert_eq!(shown + dropped, 120.0);
}

#[test]
fn a_wrong_option_is_an_error() {
    assert!(!run(&["--unknown"]).status.success());
}

/// Windows programs carry their icon. Elsewhere it belongs to the package.
#[test]
fn the_windows_program_contains_every_icon_size() {
    if !PROGRAM.ends_with(".exe") {
        return;
    }
    let program = std::fs::read(PROGRAM).unwrap();
    let icon = std::fs::read(repository("assets/medium.ico")).unwrap();
    let number = |at: usize, length: usize| {
        let bytes = &icon[at..at + length];
        bytes.iter().rev().fold(0, |sum, b| sum << 8 | *b as usize)
    };
    // An .ico file is a 6-byte header, then 16 bytes per picture: size at 8, position at 12.
    let count = number(4, 2);
    assert!(count > 0);
    for entry in (0..count).map(|i| 6 + i * 16) {
        let (size, at) = (number(entry + 8, 4), number(entry + 12, 4));
        let picture = &icon[at..at + size];
        // Comparing only where the first bytes match keeps this fast.
        let found = program
            .windows(size)
            .any(|part| part[..16] == picture[..16] && part == picture);
        assert!(found, "a picture of {size} bytes is missing");
    }
}

/// Pauses a video, goes to a time, and returns what the program printed.
fn look_at(file: &Path, commands: &[&str], time: f64) -> String {
    let go = format!("Go to={time}");
    browse(file, &[&[PAUSE], commands, &[&go]].concat())
}

#[test]
fn shows_the_subtitles_that_a_video_contains() {
    let [several, wanted, _, disc, ..] = &WITH_SUBTITLES;
    let next = "Subtitles";
    let cases = [
        // Only what the file asks for appears by itself.
        (wanted, &[][..], 1.5, "English", "We leave"),
        (wanted, &[], 1.9, "English", ""),
        (wanted, &[], 2.5, "English", "when the tide does."),
        (several, &[], 1.5, "off", ""),
        (several, &[next], 1.5, "English", "We leave"),
        (
            several,
            &[next; 2],
            2.5,
            "German (Full)",
            "when the tide does.",
        ),
        (several, &[next; 3], 1.5, "off", ""),
        (disc, &[], 1.5, "Track 1", "a drawing of 200 x 30"),
    ];
    std::thread::scope(|threads| {
        for (recipe, commands, time, name, text) in cases {
            threads.spawn(move || {
                let found = look_at(&with_subtitles(recipe).unwrap(), commands, time);
                assert_eq!(value(&found, "subtitles"), name, "{}", recipe.name);
                assert_eq!(value(&found, "subtitle text"), text, "{}", recipe.name);
            });
        }
    });
}

#[test]
fn shows_the_closed_captions_inside_the_pictures() {
    let file = captions::video(captions::Codec::H264, "mp4").unwrap();
    let file = file.to_str().unwrap();
    // They are offered once they appear, and stay off until chosen.
    let found = run(&[file, "--stats", "--exit-at-end"]);
    assert_eq!(value(&assert_clean(&found), "subtitles"), "off");
    let chosen = ["--at", "2", "Subtitles", "--stats", "--exit-at-end"];
    let found = assert_clean(&run(&[&[file][..], &chosen].concat()));
    assert_eq!(value(&found, "subtitles"), "Closed captions");
    assert_eq!(value(&found, "subtitle text"), "WORLD");
}

/// A folder of its own for a test, with a history that is still empty.
fn history_folder(name: &str, files: &[(&str, &Recipe)]) -> (PathBuf, PathBuf) {
    let folder = test_media::folder(&format!("history {name}"), files).unwrap();
    let history = folder.join("history.txt");
    let _ = std::fs::remove_file(&history);
    let _ = std::fs::remove_file(folder.join("history.damaged"));
    (history, folder)
}

/// Runs the program with a history file and returns what it printed.
fn recall(history: &Path, arguments: &[&str]) -> String {
    let history = ["--stats", "--history", history.to_str().unwrap()];
    assert_clean(&run(&[&history[..], arguments].concat()))
}

/// Watches a file for a moment at a time.
fn watch(history: &Path, film: &str, time: u32) -> String {
    let go = format!("Go to={time}");
    recall(history, &[film, "--at", "0.5", &go, "--exit-after", "1.5"])
}

/// What the program kept.
fn kept(history: &Path) -> String {
    std::fs::read_to_string(history).unwrap_or_default()
}

#[test]
fn a_video_goes_on_where_it_was_stopped() {
    let (history, folder) = history_folder("resume", &[("long.mp4", &test_media::LONG)]);
    let film = folder.join("long.mp4");
    let film = film.to_str().unwrap();
    let again = |more: &[&str]| {
        let options = [&[film, "--exit-after", "1.5"], more].concat();
        recall(&history, &options)
    };
    assert_eq!(value(&again(&[]), "resumed"), "-");
    // Someone who only just began starts from the beginning.
    watch(&history, film, 20);
    assert_eq!(value(&again(&[]), "resumed"), "-");
    watch(&history, film, 200);
    let text = again(&[]);
    let resumed = number(&text, "resumed");
    assert!(resumed > 200.0 && resumed < 203.0, "{resumed}");
    assert!(number(&text, "position") > resumed);
    assert!(value(&text, "note").starts_with("Resumed at 3:2"));
    let text = again(&["--at", "0.5", "Go to start"]);
    assert!(number(&text, "position") < 2.0);
    // Nor does one go on with what was almost finished.
    watch(&history, film, 390);
    assert_eq!(value(&again(&[]), "resumed"), "-");
}

#[test]
fn the_start_page_shows_and_opens_what_was_opened_last() {
    let (png, flac) = (&test_media::STILLS[0], &test_media::FLAC);
    let files = [
        ("long.mp4", &test_media::LONG),
        ("1.png", png),
        ("2.png", png),
        ("a.flac", flac),
        ("b.flac", flac),
    ];
    let (history, folder) = history_folder("recent", &files);
    let file = |name: &str| folder.join(name).display().to_string();
    watch(&history, &file("long.mp4"), 200);
    for name in ["1.png", "a.flac"] {
        recall(&history, &[&file(name), "--exit-after", "1.5"]);
    }
    let start = recall(&history, &["--exit-after", "1.5"]);
    assert_eq!(value(&start, "page"), "Start");
    let cards = ["recent video", "recent music", "recent pictures"];
    assert_eq!(
        values(&start, cards),
        [
            "long | 4 min left | 50%",
            "history recent | 2 songs",
            "history recent | 2 pictures"
        ]
    );
    for (kind, page, name) in [
        ("video", "Video", "long.mp4"),
        ("music", "Sound", "a.flac"),
        ("pictures", "Picture", "1.png"),
    ] {
        let open = format!("Open recent={kind}");
        let text = recall(&history, &["--at", "0.5", &open, "--exit-after", "2"]);
        assert_eq!(values(&text, ["page", "name"]), [page, name]);
    }
}

#[test]
fn private_mode_and_a_history_that_is_off_record_nothing() {
    let (history, folder) = history_folder("private", &[("long.mp4", &test_media::LONG)]);
    let film = folder.join("long.mp4");
    let film = film.to_str().unwrap();
    let go = [film, "--at", "0.5", "Go to=200", "--exit-after", "1.5"];
    for option in [&["--private"][..], &["--set", "history=off"]] {
        recall(&history, &[&go[..], option].concat());
        assert!(!history.exists(), "{option:?}");
    }
    watch(&history, film, 200);
    let before = kept(&history);
    // Nothing of the past is shown or used.
    let text = recall(&history, &["--private", "--exit-after", "1"]);
    assert_eq!(values(&text, ["private", "recent video"]), ["true", "-"]);
    let text = recall(&history, &[film, "--private", "--exit-after", "1.5"]);
    assert_eq!(value(&text, "resumed"), "-");
    assert_eq!(kept(&history), before);
    // What happens after private mode is turned on doesn't count either.
    let options = [film, "--at", "0.5", "Private mode", "--at", "0.7"];
    let rest = ["Go to=100", "--exit-after", "1.7"];
    recall(&history, &[&options[..], &rest].concat());
    let text = recall(&history, &[film, "--exit-after", "1"]);
    let resumed = number(&text, "resumed");
    assert!(resumed > 200.0 && resumed < 204.0, "{resumed}");
}

#[test]
fn the_history_is_cleared_only_when_asked_twice() {
    let (history, folder) = history_folder("clear", &[("long.mp4", &test_media::LONG)]);
    watch(&history, folder.join("long.mp4").to_str().unwrap(), 200);
    let once = ["--at", "0.5", "Clear history"];
    recall(&history, &[&once[..], &["--exit-after", "1"]].concat());
    assert!(kept(&history).contains("long.mp4"));
    std::fs::write(folder.join("history.damaged"), "a copy of old names").unwrap();
    let twice = ["--at", "0.6", "Clear history", "--exit-after", "1"];
    let text = recall(&history, &[&once[..], &twice].concat());
    assert_eq!(value(&text, "recent video"), "-");
    assert_eq!(kept(&history), "history 1\n");
    assert!(!folder.join("history.damaged").exists());
}

#[test]
fn a_file_that_is_gone_says_so_and_is_forgotten() {
    let (history, folder) = history_folder("gone", &[("long.mp4", &test_media::LONG)]);
    let film = folder.join("gone.mp4");
    std::fs::copy(folder.join("long.mp4"), &film).unwrap();
    watch(&history, film.to_str().unwrap(), 200);
    std::fs::remove_file(&film).unwrap();
    let text = recall(&history, &["--exit-after", "1.5"]);
    assert_eq!(
        value(&text, "recent video"),
        "gone | 4 min left | 50% | missing"
    );
    let open = ["--at", "0.5", "Open recent=video", "--exit-after", "1.5"];
    let text = recall(&history, &open);
    assert_eq!(value(&text, "page"), "Problem");
    assert!(!kept(&history).contains("gone.mp4"));
}

#[test]
fn a_damaged_history_is_kept_aside_and_a_crash_loses_nothing() {
    let png = &test_media::STILLS[0];
    let (history, folder) = history_folder("damaged", &[("1.png", png)]);
    let damaged = "history 1\nnonsense\n";
    std::fs::write(&history, damaged).unwrap();
    let picture = folder.join("1.png");
    let history_option = history.to_str().unwrap();
    let picture = picture.to_str().unwrap();
    // Ended without any warning, as a crash does it.
    let mut program = Command::new(PROGRAM)
        .args(["--background", "--exit-after", "30", "--history"])
        .args([history_option, picture])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start the program");
    let asked = std::time::Instant::now();
    while !kept(&history).contains("1.png") && asked.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    program.kill().unwrap();
    program.wait().unwrap();
    assert!(kept(&history).contains("1.png"));
    let copy = std::fs::read_to_string(folder.join("history.damaged"));
    assert_eq!(copy.unwrap(), damaged);
    // And the next start reads it.
    let text = recall(&history, &["--exit-after", "1"]);
    assert_eq!(
        value(&text, "recent pictures"),
        "history damaged | 1 picture"
    );
}

#[test]
fn two_windows_at_once_keep_what_both_opened() {
    let (png, flac) = (&test_media::STILLS[0], &test_media::FLAC);
    let (history, folder) = history_folder("two", &[("1.png", png), ("a.flac", flac)]);
    std::thread::scope(|threads| {
        for name in ["1.png", "a.flac"] {
            let (history, file) = (&history, folder.join(name));
            threads.spawn(move || {
                let file = file.to_str().unwrap();
                recall(history, &[file, "--exit-after", "3"]);
            });
        }
    });
    let text = kept(&history);
    assert!(text.contains("1.png") && text.contains("a.flac"), "{text}");
}

#[test]
fn a_playlist_goes_on_inside_a_film() {
    let files = [
        ("short.mp4", &test_media::SEEKING[0]),
        ("long.mp4", &test_media::LONG),
    ];
    let (history, folder) = history_folder("list", &files);
    let list = folder.join("list.m3u");
    std::fs::write(&list, "short.mp4\nlong.mp4\n").unwrap();
    let list = list.to_str().unwrap();
    let stop = ["--at", "0.5", "Next", "--at", "1.5", "Go to=200"];
    let options = [&[list][..], &stop, &["--exit-after", "2.5"]].concat();
    recall(&history, &options);
    let text = recall(&history, &[list, "--exit-after", "1.5"]);
    assert_eq!(value(&text, "file"), "2 of 2");
    let resumed = number(&text, "resumed");
    assert!(resumed > 200.0 && resumed < 203.0, "{resumed}");
}

#[test]
fn a_video_that_starts_by_itself_starts_at_its_beginning() {
    let files = [
        ("a.mp4", &test_media::SEEKING[0]),
        ("b.mp4", &test_media::LONG),
    ];
    let (history, folder) = history_folder("next", &files);
    watch(&history, folder.join("b.mp4").to_str().unwrap(), 200);
    let first = folder.join("a.mp4");
    let skip = ["--at", "0.7", "Go to=3.5", "--exit-after", "3"];
    let options = [first.to_str().unwrap(), "--set", "next-video=on"];
    let text = recall(&history, &[&options[..], &skip].concat());
    assert_eq!(values(&text, ["file", "resumed"]), ["2 of 2", "-"]);
    assert!(number(&text, "position") < 4.0);
}

/// An empty place for a settings file.
fn settings_file(name: &str) -> PathBuf {
    let folder = test_media::folder("settings", &[]).unwrap();
    let file = folder.join(format!("{name}.toml"));
    let _ = std::fs::remove_file(&file);
    file
}

/// Runs commands with a settings file, half a second apart.
fn adjust(file: &Path, media: &Path, commands: &[&str]) -> (String, String) {
    let times: Vec<_> = (1..=commands.len())
        .map(|i| format!("{}", 0.5 * i as f64))
        .collect();
    let end = format!("{}", 0.5 * (commands.len() + 1) as f64);
    let mut options = vec![media.to_str().unwrap(), "--stats", "--exit-after", &end];
    options.extend(["--settings", file.to_str().unwrap()]);
    for (time, command) in times.iter().zip(commands) {
        options.extend(["--at", time, command]);
    }
    let output = run(&options);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    (assert_clean(&output), errors)
}

#[test]
fn volume_shuffle_and_repeat_are_remembered() {
    let list = playlist("remember.m3u", "1.flac\n2.flac\n3.flac\n");
    let file = settings_file("remember");
    let names = ["volume", "shuffled", "repeat"];
    let commands = ["Volume=0.4", "Louder", "Mute", "Shuffle", "Repeat"];
    let (text, _) = adjust(&file, &list, &commands);
    assert_eq!(values(&text, names), ["0.45, muted", "true", "All"]);
    // A program that starts without sound would look broken.
    let (text, _) = adjust(&file, &list, &[]);
    assert_eq!(values(&text, names), ["0.45", "true", "All"]);
    // One song again and again is nothing for tomorrow.
    adjust(&file, &list, &["Shuffle", "Repeat"]);
    let (text, _) = adjust(&file, &list, &[]);
    assert_eq!(values(&text, names), ["0.45", "false", "All"]);
    // Nor is anything, if the user doesn't want it.
    adjust(&file, &list, &["Set=remember=off", "Volume=0.1"]);
    let (text, _) = adjust(&file, &list, &[]);
    assert_eq!(values(&text, names), ["1", "false", "Off"]);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("remember = false") && text.contains("volume = 45"),
        "{text}"
    );
}

#[test]
fn changed_keys_are_kept_in_the_settings_file() {
    let song = test_media::FLAC.file().unwrap();
    let file = settings_file("keys");
    std::fs::write(&file, "# Mine\ntheme = \"dark\"\n").unwrap();
    adjust(&file, &song, &["Assign keys=Mute=Ctrl+J"]);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("# Mine") && text.contains("Mute = [\"Ctrl+J\"]"),
        "{text}"
    );
    // The next start reads them, and resetting forgets them.
    let (_, errors) = adjust(&file, &song, &["Reset keys="]);
    assert!(!errors.contains("settings"), "{errors}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("Ctrl+J"), "{text}");
}

#[test]
fn shows_the_cover_and_the_waveform_of_a_song() {
    // Alone, so that no other song follows.
    let folder = test_media::folder("covered", &[("covered.flac", &test_media::COVERED)]);
    let song = folder.unwrap().join("covered.flac");
    let text = browse(&song, &["Play or pause", "Play or pause"]);
    let art = value(&text, "art");
    assert_eq!(
        art, "cover 64 x 64, 120 bars, Tones \u{b7} FLAC 44.1 kHz",
        "{text}"
    );
}

#[test]
fn a_broken_settings_file_stays_as_it_is() {
    let song = test_media::FLAC.file().unwrap();
    let file = settings_file("broken");
    std::fs::write(&file, "theme = \"dark\"\nskip-time 5\n").unwrap();
    let (text, errors) = adjust(&file, &song, &["Set=skip-time=10"]);
    assert_eq!(value(&text, "settings"), "skip-time=10");
    assert!(
        errors.contains("the settings can't be read: line 2 is not valid"),
        "{errors}"
    );
    assert!(errors.contains("the settings can't be saved"), "{errors}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text, "theme = \"dark\"\nskip-time 5\n");
    // A value that makes no sense doesn't spoil the others.
    std::fs::write(&file, "theme = \"pink\"\nskip-time = 7\n").unwrap();
    let (text, errors) = adjust(&file, &song, &[]);
    assert_eq!(value(&text, "settings"), "skip-time=7");
    assert!(errors.contains("wrong values: theme"), "{errors}");
}

#[test]
fn tests_and_measurements_have_no_settings() {
    let song = test_media::FLAC.file().unwrap();
    let text = browse(&song, &["Set=theme=light"]);
    assert_eq!(value(&text, "settings"), "theme=light");
    assert_eq!(value(&browse(&song, &[]), "settings"), "");
}

#[test]
fn a_video_waits_while_the_settings_are_open() {
    let film = test_media::SEEKING[0].file().unwrap();
    let text = browse(&film, &["Settings"]);
    assert_eq!(value(&text, "page"), "Settings");
    let paused = number(&text, "position");
    assert!(paused < 1.4, "{paused}");
    let text = browse(&film, &["Settings", "Settings"]);
    assert_eq!(value(&text, "page"), "Video");
    assert!(number(&text, "position") > 1.2);
    // It was paused before, so it still is.
    let text = browse(&film, &["Play or pause", "Settings", "Settings", "Mute"]);
    assert!(number(&text, "position") < 1.4);
    // Another file closes the page, and music doesn't wait at all.
    let song = test_media::FLAC.file().unwrap();
    let open = format!("Open={}", song.display());
    let text = browse(&film, &["Settings", &open, "Settings"]);
    assert_eq!(value(&text, "page"), "Settings");
    assert!(number(&text, "position") > 0.6);
}

#[test]
fn the_settings_page_stays_open_when_the_next_song_starts() {
    let list = playlist("page.m3u", "1.flac\n2.flac\n");
    let options = [list.to_str().unwrap(), "--stats", "--at", "1", "Settings"];
    let text = assert_clean(&run(&[&options[..], &["--exit-after", "5"]].concat()));
    assert_eq!(values(&text, ["file", "page"]), ["2 of 2", "Settings"]);
}

#[test]
fn settings_change_what_the_keys_do() {
    let film = test_media::SEEKING[0].file().unwrap();
    let steps = ["Set=skip-time=2", "Set=volume-step=20"];
    let keys = [
        "Play or pause",
        "Go to start",
        "Forward",
        "Quieter",
        "Quieter",
    ];
    let text = browse(&film, &[&steps[..], &keys].concat());
    assert_eq!(value(&text, "position"), "2.000 s");
    assert_eq!(value(&text, "volume"), "0.6");
    let text = browse(
        &film,
        &["Larger subtitles", "Set=skip-time=30", "Reset=skip-time"],
    );
    assert_eq!(value(&text, "settings"), "subtitle-size=110");
}

#[test]
fn the_window_can_be_maximised() {
    let film = test_media::SEEKING[0].file().unwrap();
    let names = ["maximised", "full screen"];
    let look = |commands: &[&str]| browse(&film, commands);
    let text = look(&[]);
    assert_eq!(values(&text, names), ["false", "false"]);
    assert_eq!(values(&look(&["Maximise"]), names), ["true", "false"]);
    let twice = look(&["Maximise", "Minimise", "Maximise"]);
    assert_eq!(values(&twice, names), ["false", "false"]);
    // Both at once make no sense.
    let text = look(&["Full screen", "Maximise"]);
    assert_eq!(values(&text, names), ["true", "false"]);
}

#[test]
fn the_first_video_can_fill_the_screen() {
    let film = test_media::SEEKING[0].file().unwrap();
    let open = |set: &str, commands: &[&str]| {
        let mut options = vec![film.to_str().unwrap(), "--stats", "--set", set];
        options.extend(["--exit-after", "2"]);
        commands
            .iter()
            .for_each(|c| options.extend(["--at", "1", c]));
        value(&assert_clean(&run(&options)), "full screen").to_string()
    };
    assert_eq!(open("full-screen=on", &[]), "true");
    assert_eq!(open("full-screen=off", &[]), "false");
    // Someone who left it doesn't want it back with the next file.
    let again = format!("Open={}", film.display());
    let commands = ["Leave full screen", &again];
    assert_eq!(open("full-screen=on", &commands), "false");
}

#[test]
fn the_next_video_can_start_by_itself() {
    let video = &test_media::SEEKING[0];
    let picture = &test_media::STILLS[0];
    let files = [("1.mp4", video), ("2.png", picture), ("3.mp4", video)];
    let folder = test_media::folder("series", &files).unwrap();
    let film = folder.join("1.mp4");
    let watch = |set: &str| {
        let skip = ["--at", "0.7", "Go to=3.5", "--exit-after", "3"];
        let options = [film.to_str().unwrap(), "--stats", "--set", set];
        assert_clean(&run(&[&options[..], &skip].concat()))
    };
    let text = watch("next-video=on");
    assert_eq!(values(&text, ["file", "page"]), ["3 of 3", "Video"]);
    assert_eq!(value(&watch("next-video=off"), "file"), "1 of 3");
}

#[test]
fn the_preferred_languages_are_chosen() {
    let film = test_media::TRACKS[0].file().unwrap();
    let sound = |set: &str| {
        let options = [
            film.to_str().unwrap(),
            "--stats",
            "--set",
            set,
            "--exit-after",
            "1",
        ];
        value(&assert_clean(&run(&options)), "sound track").to_string()
    };
    assert_eq!(sound("sound-language=de"), "German");
    // Without that language, it is the same as without a wish.
    assert_eq!(sound("sound-language=vi"), sound("sound-language=any"));

    let files = [("film.de.srt", SRT), ("film.en.srt", SRT)];
    let film = folder_with_subtitles("languages", &files).join("film.mp4");
    for (settings, expected) in [
        (&["Set=subtitle-language=any"][..], "German"),
        (&["Set=subtitle-language=en"], "English"),
        (&["Set=subtitle-language=en", "Set=subtitles=off"], "off"),
    ] {
        assert_eq!(value(&browse(&film, settings), "subtitles"), expected);
    }
}

/// A folder with a video, and subtitles beside it.
fn folder_with_subtitles(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder = test_media::folder(name, &[("film.mp4", &test_media::SEEKING[0])]).unwrap();
    for (name, text) in files {
        std::fs::write(folder.join(name), text).unwrap();
    }
    folder
}

#[test]
fn shows_the_subtitles_beside_a_video() {
    let other = SRT.replace("We leave", "Wir gehen");
    let files = [
        ("film.en.srt", SRT),
        ("film.srt", "no subtitles"),
        ("other.srt", &other),
    ];
    let folder = folder_with_subtitles("beside", &files);
    let film = folder.join("film.mp4");
    let found = look_at(&film, &[], 1.5);
    assert_eq!(value(&found, "subtitles"), "English");
    assert_eq!(value(&found, "subtitle text"), "We leave");
    assert_eq!(value(&found, "file"), "1 of 1");

    // The user can add one without disturbing the video.
    let open = format!("Open={}", folder.join("other.srt").display());
    let found = look_at(&film, &[&open], 1.5);
    assert_eq!(value(&found, "subtitles"), "other.srt");
    assert_eq!(value(&found, "subtitle text"), "Wir gehen");
    assert_eq!(value(&found, "page"), "Video");

    // One that can't be read leaves the video alone, and says why.
    let output = run(&[
        film.to_str().unwrap(),
        "--stats",
        "--at",
        "1",
        "Subtitles",
        "--exit-after",
        "2",
    ]);
    let found = assert_clean(&output);
    assert_eq!(value(&found, "subtitles"), "off");
    let note = "There are no subtitles in this file.";
    assert_eq!(value(&found, "note"), note);
    assert_eq!(value(&found, "page"), "Video");
}

#[test]
fn subtitles_without_a_video_say_what_to_do() {
    let folder = folder_with_subtitles("alone", &[("film.srt", SRT)]);
    let found = browse(&folder.join("film.srt"), &[]);
    assert_eq!(value(&found, "page"), "Problem");
}

#[test]
fn subtitles_can_be_shifted_and_resized() {
    let film = folder_with_subtitles("shifted", &[("film.srt", SRT)]).join("film.mp4");
    let found = look_at(&film, &["Subtitles later"; 3], 1.2);
    assert_eq!(value(&found, "subtitle text"), "");
    assert_eq!(value(&found, "note"), "Subtitles 0.3 s later");
    let found = look_at(&film, &["Subtitles earlier"; 2], 0.9);
    assert_eq!(value(&found, "subtitle text"), "We leave");
    assert_eq!(value(&found, "note"), "Subtitles 0.2 s earlier");
    let found = look_at(&film, &["Larger subtitles"; 2], 1.0);
    assert_eq!(number(&found, "subtitle size"), 1.2);
}

#[test]
fn subtitles_come_and_go_on_time() {
    let file = with_subtitles(&WITH_SUBTITLES[1]).unwrap();
    let output = run(&[file.to_str().unwrap(), "--stats", "--exit-at-end"]);
    let text = assert_clean(&output);
    println!("{text}");
    let changes = number(&text, "subtitle changes");
    // The two texts are 200 ms apart. A GPU that the processor imitates can take longer than that
    // for one drawing, and then a change that is over already is not drawn.
    if value(&text, "gpu") == "Microsoft Basic Render Driver" {
        assert!((2.0..=4.0).contains(&changes), "{changes}");
        return;
    }
    assert_eq!(changes, 4.0);
    // Three pictures of this video. Other tests run at the same time.
    assert!(number(&text, "latest subtitle") < 120.0);
}

/// Whether the program found libass. Without it, the simple texts must appear instead.
fn has_styles(output: &Output) -> bool {
    let errors = String::from_utf8_lossy(&output.stderr);
    let is_missing = errors.contains("libass can't be loaded");
    if is_missing {
        println!("SKIPPED: {errors}");
    }
    !is_missing
}

#[test]
fn styled_subtitles_move_with_the_pictures() {
    let file = styled_file().unwrap();
    let output = run(&[file.to_str().unwrap(), "--stats", "--exit-at-end"]);
    let text = assert_clean(&output);
    println!("{text}");
    if !has_styles(&output) {
        return;
    }
    // One box that stands still, and one that moves with each of 25 pictures. Other tests run at
    // the same time, so a few pictures may be dropped.
    let count = number(&text, "styled subtitles");
    assert!((20.0..=27.0).contains(&count), "{count}");
    // The interface has nothing to draw.
    assert_eq!(number(&text, "subtitle changes"), 0.0);
}

#[test]
fn styled_subtitles_need_no_libass_to_be_read() {
    let words = STYLED.replace("\\p1}m 0 0 l 50 0 50 20 0 20", "}when the tide does.");
    let folder = folder_with_subtitles("simple", &[("film.ass", &words)]);
    let is_libass = |file: std::fs::DirEntry| {
        let name = file.file_name().to_string_lossy().to_lowercase();
        name.starts_with("ass") || name.starts_with("libass")
    };
    let path = std::env::var_os("PATH").unwrap();
    let others = std::env::split_paths(&path).filter(|folder| {
        let mut files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        !files.any(is_libass)
    });
    let path = std::env::join_paths(others).unwrap();
    let film = folder.join("film.mp4");
    let options = [film.to_str().unwrap(), "--stats", "--exit-at-end"];
    let output = run_in(&options, Some(Path::new(&path)));
    let text = assert_clean(&output);
    println!("{text}");
    // Linux and macOS may have it in a folder of the system.
    if !has_styles(&output) {
        assert_eq!(number(&text, "subtitle changes"), 2.0);
        assert_eq!(number(&text, "styled subtitles"), 0.0);
    }
}

#[test]
fn styled_subtitles_beside_a_video_follow_every_change() {
    let film = folder_with_subtitles("styled", &[("film.ass", STYLED)]).join("film.mp4");
    let count = |commands: &[&str], time: f64| {
        let go = format!("Go to={time}");
        let commands = [&[PAUSE, &go], commands].concat();
        number(&browse(&film, &commands), "styled subtitles")
    };
    let output = run(&[film.to_str().unwrap(), "--exit-after", "2"]);
    if !has_styles(&output) {
        return;
    }
    // The paused picture gets its text, and another one once anything changes.
    assert_eq!(count(&[], 0.5), 0.0);
    assert_eq!(count(&[], 1.5), 1.0);
    assert_eq!(count(&["Larger subtitles"], 1.5), 2.0);
    assert_eq!(count(&["Subtitles later"; 2], 2.5), 3.0);
    assert_eq!(count(&["Subtitles", "Subtitles"], 1.5), 2.0);
}

#[test]
fn another_sound_track_does_not_stop_the_picture() {
    let next = "Sound track";
    std::thread::scope(|threads| {
        for recipe in &test_media::TRACKS {
            threads.spawn(move || {
                let text = browse(&recipe.file().unwrap(), &[next; 4]);
                // Around once, and one more.
                assert_eq!(value(&text, "sound track"), "German", "{}", recipe.name);
                assert_eq!(value(&text, "note"), "Sound track: German");
                assert_eq!(number(&text, "sound gaps"), 0.0);
                let time = number(&text, "slowest sound change");
                assert!(time > 0.0 && time < 500.0);
                // The tests share the computer, so this only finds a real stop.
                assert!(number(&text, "longest gap") < 400.0);
                // Three seconds passed, and time never went back.
                assert!(number(&text, "position") > 2.5);
            });
        }
    });
}

#[test]
fn the_sound_track_changes_while_paused() {
    let file = test_media::TRACKS[0].file().unwrap();
    let text = browse(&file, &[PAUSE, "Sound track"]);
    // It is ready before anyone plays it, and the picture stays.
    assert!(number(&text, "slowest sound change") > 0.0);
    assert!(number(&text, "position") < 1.5);
    // Ten times, and the place stays the same.
    let text = look_at(&file, &[], 3.0);
    let place = number(&text, "position");
    let changes = ["--at", "2", "Sound track"].repeat(10);
    let options = [
        &["--at", "1", PAUSE, "--at", "1.5", "Go to=3"],
        &changes[..],
    ]
    .concat();
    let options = [&options[..], &["--exit-after", "3"]].concat();
    let text = play_with(&test_media::TRACKS[0], &options);
    assert!((number(&text, "position") - place).abs() < 0.005);
    let text = browse(&file, &[PAUSE, "Sound track", PAUSE]);
    assert_eq!(value(&text, "sound track"), "German");
    assert_eq!(number(&text, "sound gaps"), 0.0);
}

#[test]
fn a_sound_track_can_end_before_the_video() {
    let next = "Sound track";
    // The second track is already over, and the first one goes on from the right place.
    let there = ["--at", "1.5", next, "--exit-at-end"];
    let back = ["--at", "1.5", next, "--at", "2.5", next, "--exit-at-end"];
    for (options, name) in [(&there[..], "German"), (&back[..], "English")] {
        let text = play_with(&test_media::SHORT_TRACK, options);
        assert_eq!(value(&text, "sound track"), name);
        assert!((number(&text, "position") - 4.0).abs() < 0.1);
        assert!(number(&text, "longest gap") < 400.0);
    }
    // Just before the end and after it, where nothing starts again.
    let late = [
        "--at",
        "1",
        "Go to=11.7",
        "--at",
        "1.1",
        next,
        "--exit-at-end",
    ];
    let after = [
        "--at",
        "1",
        "Go to=11.9",
        "--at",
        "2.5",
        next,
        "--exit-after",
        "3.5",
    ];
    for options in [&late[..], &after[..]] {
        let text = play_with(&test_media::TRACKS[0], options);
        assert!((number(&text, "position") - 12.0).abs() < 0.1);
    }
}

#[test]
fn the_choice_of_a_sound_track_counts_for_the_next_file() {
    let [first, second] = &test_media::TRACKS;
    let open = format!("Open={}", second.file().unwrap().display());
    let text = browse(&first.file().unwrap(), &["Sound track", &open]);
    assert_eq!(value(&text, "sound track"), "German");
    let text = browse(&test_media::SEEKING[0].file().unwrap(), &["Sound track"]);
    assert_eq!(value(&text, "note"), "This file has only one sound track");
}

#[test]
fn a_picture_can_be_enlarged_and_turned() {
    let photo = test_media::WIDE_PICTURE.file().unwrap();
    // The size of the window depends on the scale of the display.
    let fitted = number(&browse(&photo, &[]), "zoom");
    let (lying, upright) = ("3840 x 2160", "2160 x 3840");
    let cases = [
        (&["Zoom in"][..], fitted * 1.25, lying, false),
        (&["Zoom in", "Zoom out"], fitted, lying, true),
        (&["Full size"], 100.0, lying, false),
        (&["Zoom=2", "Rotate"], 200.0, upright, false),
        (
            &["Full size", "Look right", "Fit to window"],
            fitted,
            lying,
            true,
        ),
        (&["Rotate", "Rotate left"], fitted, lying, true),
        (&["Rotate left"], fitted * 9.0 / 16.0, upright, true),
    ];
    std::thread::scope(|threads| {
        for (commands, percent, size, fits) in cases {
            let photo = &photo;
            threads.spawn(move || {
                let text = browse(photo, commands);
                assert!(
                    (number(&text, "zoom") - percent).abs() < 0.15,
                    "{commands:?}"
                );
                let zoom = value(&text, "zoom");
                assert!(zoom.contains(size) && zoom.ends_with("fits") == fits);
                // The picture itself is not opened or decoded again.
                assert_eq!(number(&text, "shown"), 1.0);
                assert!(number(&text, "slowest look") > 0.0);
            });
        }
    });
}

#[test]
fn the_keys_look_around_in_an_enlarged_picture() {
    let photo = test_media::WIDE_PICTURE.file().unwrap();
    let text = browse(
        &photo,
        &["Full size", "Look right", "Look down", "Look down"],
    );
    let middle = value(&text, "middle")
        .split(", ")
        .map(|v| v.parse::<f64>().unwrap());
    let middle: Vec<f64> = middle.collect();
    // The window has the shape of the picture, so its tenth is as much of it both ways.
    let (right, down) = (middle[0] - 0.5, middle[1] - 0.5);
    assert!(
        right > 0.01 && (down - 2.0 * right).abs() < 0.005,
        "{middle:?}"
    );
}

#[test]
fn every_picture_is_first_shown_whole() {
    let recipes = [&test_media::WIDE_PICTURE, &test_media::STILLS[0]];
    let folder = test_media::folder("zoom", &[("1.png", recipes[0]), ("2.png", recipes[1])]);
    let folder = folder.unwrap();
    let text = browse(&folder.join("1.png"), &["Zoom=3", "Next"]);
    assert_eq!(value(&text, "zoom"), "100.0 % of 300 x 200, fits");
    let text = browse(&folder.join("1.png"), &["Zoom=3", "Next", "Previous"]);
    assert!(value(&text, "zoom").ends_with("3840 x 2160, fits"));
    // A video can be enlarged and turned too.
    let text = browse(&test_media::UPRIGHT.file().unwrap(), &["Zoom=3", "Rotate"]);
    assert_eq!(value(&text, "zoom"), "300.0 % of 640 x 360");
}

#[test]
fn files_are_deleted_renamed_and_moved_and_that_can_be_undone() {
    let png = &test_media::STILLS[0];
    let files = [("1.png", png), ("2.png", png), ("3.png", png)];
    // What an earlier run left there would be in the way.
    let fresh = |name: &str, files: &[(&str, &Recipe)]| {
        let _ = std::fs::remove_dir_all(test_media::folder(name, &[]).unwrap());
        test_media::folder(name, files).unwrap()
    };
    let folder = fresh("organising", &files);
    let other = fresh("organising target", &[("3.png", png)]);
    let inside = |name: &str| folder.join(name).exists();
    let first = folder.join("1.png");

    // The next file takes the place of one that leaves, and the last has the one before it.
    let text = browse(&first, &["Delete", "Undo"]);
    assert_eq!(values(&text, ["file", "note"]), ["1 of 3", "1.png is back"]);
    assert!(inside("1.png"));
    // An undo that comes before the delete has ended waits for it.
    let path = first.to_str().unwrap();
    let at_once = ["--at", "1", "Delete", "--at", "1", "Undo"];
    let options = [&[path, "--stats", "--exit-after", "2"][..], &at_once].concat();
    let text = assert_clean(&run(&options));
    assert_eq!(values(&text, ["file", "note"]), ["1 of 3", "1.png is back"]);
    assert!(inside("1.png"));
    let text = browse(&first, &["Rename to=cover", "Next", "Undo"]);
    assert_eq!(values(&text, ["file", "note"]), ["1 of 3", "1.png is back"]);
    assert!(inside("1.png") && !inside("cover.png"));
    let text = browse(&first, &["Rename to=cover"]);
    assert_eq!(
        values(&text, ["page", "note"]),
        ["Picture", "Renamed to cover.png"]
    );
    assert!(inside("cover.png") && !inside("1.png"));
    std::fs::rename(folder.join("cover.png"), &first).unwrap();

    // A name that is taken changes nothing.
    let text = browse(&first, &["Rename to=2"]);
    assert_eq!(value(&text, "file"), "1 of 3");
    assert!(value(&text, "note").contains("already a file"), "{text}");
    assert!(inside("1.png") && inside("2.png"));
    let move_to = format!("Move to={}", other.display());
    let text = browse(&folder.join("3.png"), &[&move_to]);
    assert!(value(&text, "note").contains("already a file"), "{text}");
    assert_eq!(values(&text, ["file", "page"]), ["3 of 3", "Picture"]);
    assert!(inside("3.png"));

    // Sorting: one file after the other goes into the folder, and comes back.
    let text = browse(&first, &[&move_to, "Move again"]);
    assert_eq!(value(&text, "file"), "1 of 1");
    assert!(other.join("1.png").exists() && other.join("2.png").exists());
    assert!(!inside("1.png") && !inside("2.png"));
    std::fs::rename(other.join("1.png"), &first).unwrap();
    std::fs::rename(other.join("2.png"), folder.join("2.png")).unwrap();
    let text = browse(&first, &[&move_to, "Undo"]);
    assert_eq!(value(&text, "file"), "1 of 3");
    assert!(inside("1.png") && !other.join("1.png").exists());
}

#[test]
fn a_video_that_plays_can_be_deleted_and_brought_back() {
    let folder = test_media::folder("deleted video", &[("1.mp4", &test_media::H264)]).unwrap();
    let file = folder.join("1.mp4");
    let since = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
    // With nothing left, the start page shows.
    let text = browse(&file, &["Play or pause", "Play or pause", "Delete"]);
    assert_eq!(values(&text, ["file", "page"]), ["-", "Start"]);
    assert!(!file.exists());
    medium_platform::restore(&file, since).unwrap();
    let text = browse(&file, &["Delete", "Undo"]);
    assert_eq!(values(&text, ["file", "page"]), ["1 of 1", "Video"]);
    assert!(file.exists());
}

#[test]
fn a_playlist_does_not_change_files() {
    let list = playlist("kept.m3u8", "1.png\n2.png\n");
    let folder = list.parent().unwrap();
    let png = test_media::STILLS[0].file().unwrap();
    for name in ["1.png", "2.png"] {
        std::fs::copy(&png, folder.join(name)).unwrap();
    }
    let text = browse(&list, &["Delete"]);
    assert_eq!(
        value(&text, "note"),
        "Files can't be changed from a playlist"
    );
    assert!(folder.join("1.png").exists());
}

/// A copy of the file with a video codec that nothing knows.
fn with_unknown_video(recipe: &Recipe, name: &str) -> PathBuf {
    let mut bytes = std::fs::read(recipe.file().expect("make the test file")).unwrap();
    for at in 0..bytes.len() - 4 {
        if &bytes[at..at + 4] == b"FMP4" {
            bytes[at..at + 4].copy_from_slice(b"ZZZZ");
        }
    }
    let path = std::env::temp_dir().join(format!("medium-{}-{name}", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn says_which_codec_cant_be_played_and_plays_the_rest() {
    let play = |file: &Path| {
        let file = file.to_str().unwrap();
        run(&[file, "--stats", "--at", "1", "Details", "--exit-after", "3"])
    };
    // With sound, the sound plays.
    let file = with_unknown_video(&test_media::SEEKING[4], "sound-left.avi");
    let output = play(&file);
    let problems = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(problems.contains("unknown codec (ZZZZ)"), "{problems}");
    assert!(assert_clean(&output).contains("page: Sound"));
    // Without, the page says why.
    let file = with_unknown_video(&test_media::MPEG4, "nothing-left.avi");
    let output = play(&file);
    let problems = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(problems.contains("unknown codec (ZZZZ)"), "{problems}");
    assert!(assert_clean(&output).contains("page: Problem"));
}

#[test]
fn bookmarks_are_kept_followed_by_the_keys_and_cleared_with_the_history() {
    let (history, folder) = history_folder("bookmarks", &[("long.mp4", &test_media::LONG)]);
    let bookmarks = folder.join("bookmarks.txt");
    let _ = std::fs::remove_file(&bookmarks);
    let film = folder.join("long.mp4");
    let film = film.to_str().unwrap();
    let run = |commands: &[(&str, &str)], options: &[&str]| {
        let mut arguments = vec![film, "--exit-after", "3"];
        arguments.extend(commands.iter().flat_map(|(at, what)| ["--at", at, what]));
        arguments.extend(options);
        recall(&history, &arguments)
    };
    let mark = [
        ("0.5", "Play or pause"),
        ("0.6", "Go to=100"),
        ("1.0", "Bookmark"),
        ("1.2", "Go to=200"),
        ("1.6", "Bookmark"),
    ];
    // Nothing is recorded in private mode or without history.
    for option in [&["--private"][..], &["--set", "history=off"]] {
        assert_eq!(value(&run(&mark, option), "bookmarks"), "-");
        assert!(!bookmarks.exists(), "{option:?}");
    }
    assert_eq!(value(&run(&mark, &[]), "bookmarks"), "100.000, 200.000");
    let go = [
        ("0.5", "Play or pause"),
        ("0.6", "Go to=0"),
        ("1.0", "Next chapter"),
        ("1.4", "Next chapter"),
    ];
    let text = run(&go, &[]);
    assert_eq!(value(&text, "bookmarks"), "100.000, 200.000");
    assert!((number(&text, "position") - 200.0).abs() < 1.0);
    // The same command removes the one there.
    let remove = [
        ("0.5", "Play or pause"),
        ("0.6", "Go to=101"),
        ("1.0", "Bookmark"),
    ];
    assert_eq!(value(&run(&remove, &[]), "bookmarks"), "200.000");
    // A new name keeps them.
    let renamed = run(&[("0.5", "Rename to=other")], &[]);
    assert_eq!(value(&renamed, "bookmarks"), "200.000");
    assert!(kept(&bookmarks).contains("other.mp4\t200.000"));
    std::fs::rename(folder.join("other.mp4"), film).unwrap();
    let clear = [("0.5", "Clear history"), ("0.6", "Clear history")];
    run(&clear, &[]);
    assert_eq!(kept(&bookmarks), "bookmarks 1\n");
}
