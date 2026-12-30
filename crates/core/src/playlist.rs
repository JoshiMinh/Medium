// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Reads playlists. Anyone can write one, so nothing here may fail on strange contents. What makes
//! no sense is left out.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf, Prefix};

use crate::formats::{self, Kind};
use crate::text;

/// Larger files are not playlists.
const MOST_BYTES: u64 = 16 << 20;

/// Where an index of a cue sheet counts from: this many parts are a second.
const CUE_FRAMES: f64 = 75.0;

/// One file to play, or a part of one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// If the playlist gives one.
    pub title: Option<String>,
    /// How long it plays, in seconds, if the playlist says so.
    pub length: Option<f64>,
    /// Where it starts in the file, in seconds.
    pub start: f64,
    /// Where it ends, if that is before the end of the file.
    pub end: Option<f64>,
}

impl Entry {
    /// A whole file.
    pub fn file(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }

    /// What to call it in a list.
    pub fn name(&self) -> String {
        let stem = || {
            let stem = self.path.file_stem().unwrap_or(self.path.as_os_str());
            stem.to_string_lossy().into_owned()
        };
        self.title.clone().unwrap_or_else(stem)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    /// Its title, or the name of its file.
    pub name: String,
    pub entries: Vec<Entry>,
    /// How many entries are addresses on the internet, which can't be opened yet.
    pub left_out: usize,
}

/// What a playlist says about one entry, before we know what it means.
#[derive(Clone, Debug, Default)]
struct Line {
    /// A path or an address.
    target: String,
    /// Written as an address, with `%20` for a space.
    is_address: bool,
    title: String,
    artist: String,
    length: Option<f64>,
    start: f64,
    end: Option<f64>,
}

#[derive(Default)]
struct Lines {
    title: String,
    lines: Vec<Line>,
}

pub fn read(path: &Path) -> Result<Playlist, String> {
    let file = File::open(path).and_then(|file| {
        let mut bytes = Vec::new();
        file.take(MOST_BYTES + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    });
    let bytes = file.map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => "the playlist does not exist".to_string(),
        _ => format!("the playlist can't be read: {e}"),
    })?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err("the file is too large for a playlist".into());
    }
    let is_sheet = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cue"));
    let found = parse(&text::decode(&bytes), is_sheet)?;
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let folder = path.parent().unwrap_or(&path);
    let mut playlist = Playlist {
        name: match clean(&found.title) {
            title if title.is_empty() => Entry::file(path.clone()).name(),
            title => title,
        },
        ..Playlist::default()
    };
    for line in found.lines {
        let mut place = match locate(&line, folder) {
            Place::File(place) => place,
            Place::Internet => {
                playlist.left_out += 1;
                continue;
            }
            Place::Nowhere => continue,
        };
        // Otherwise a playlist that names itself would never come to an end.
        if formats::is_playlist(&place) {
            continue;
        }
        if is_sheet {
            // The songs of one file come one after the other, so look for it only once.
            let last = playlist.entries.last().filter(|last| {
                last.path.file_stem() == place.file_stem() && last.path.parent() == place.parent()
            });
            place = last.map_or_else(|| find_sound(place), |last| last.path.clone());
        }
        let title = match (clean(&line.artist), clean(&line.title)) {
            (_, title) if title.is_empty() => None,
            (artist, title) if artist.is_empty() => Some(title),
            (artist, title) => Some(format!("{artist} - {title}")),
        };
        playlist.entries.push(Entry {
            path: place,
            title,
            length: line
                .length
                .filter(|length| length.is_finite() && *length > 0.0),
            start: line.start,
            end: line.end,
        });
    }
    match (playlist.entries.is_empty(), playlist.left_out) {
        (false, _) => Ok(playlist),
        (true, 0) => Err("there is nothing in this playlist that can be opened".into()),
        (true, _) => {
            Err("this playlist has only internet addresses, which can't be opened yet".into())
        }
    }
}

/// Saves a list as an M3U file that does not exist yet. What lies below its folder is named from
/// there, so that both can be moved together.
pub fn write(path: &Path, entries: &[Entry]) -> Result<(), String> {
    if entries
        .iter()
        .any(|entry| entry.start > 0.0 || entry.end.is_some())
    {
        return Err("songs that are parts of one file can't be saved as a list".into());
    }
    let folder = path.parent().unwrap_or(path);
    let one_line = |text: &str| text.replace(['\r', '\n'], " ");
    let mut text = String::from("#EXTM3U\n");
    for entry in entries {
        let place = entry.path.strip_prefix(folder).unwrap_or(&entry.path);
        let Some(place) = place.to_str().filter(|place| !place.contains(['\r', '\n'])) else {
            return Err(format!("{} can't be written into a list", entry.name()));
        };
        let length = entry.length.map_or(-1, |length| length.round() as i64);
        // Such a line would be read as a remark.
        let dot = if place.starts_with('#') { "./" } else { "" };
        let name = one_line(&entry.name());
        text += &format!("#EXTINF:{length},{name}\n{dot}{place}\n");
    }
    File::create_new(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|e| format!("the list can't be saved: {e}"))
}

/// The content says which format it is, whatever the file is called.
fn parse(text: &str, is_sheet: bool) -> Result<Lines, String> {
    let start = text.trim_start();
    if start.starts_with('<') {
        let found = marked(text);
        let is_automatic = found.lines.is_empty() && text.contains("<smartPlaylist");
        return match is_automatic {
            true => Err("this is an automatic playlist. It has rules instead of files.".into()),
            false => Ok(found),
        };
    }
    if start
        .get(..10)
        .is_some_and(|s| s.eq_ignore_ascii_case("[playlist]"))
    {
        return Ok(pls(text));
    }
    if is_sheet {
        return Ok(cue(text));
    }
    if text.lines().any(|line| line.starts_with("#EXT-X-")) {
        return Err("this is the list of a video stream, which can't be opened yet".into());
    }
    Ok(m3u(text))
}

fn m3u(text: &str) -> Lines {
    let mut found = Lines::default();
    let mut next = Line::default();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(details) = strip_word(line, "#EXTINF:") {
            // Some programs add more before the comma, such as `logo="a,b"`.
            let mut is_quoted = false;
            let comma = details.find(|letter| {
                is_quoted ^= letter == '"';
                letter == ',' && !is_quoted
            });
            let (before, title) = details.split_at(comma.unwrap_or(details.len()));
            let length = before.split([' ', '\t']).next().unwrap_or_default();
            next.length = length.parse().ok();
            next.title = title.trim_start_matches(',').into();
        } else if let Some(title) = strip_word(line, "#PLAYLIST:") {
            found.title = title.into();
        } else if !line.starts_with('#') {
            next.target = line.into();
            found.lines.push(std::mem::take(&mut next));
        }
    }
    found
}

fn pls(text: &str) -> Lines {
    let mut lines: BTreeMap<u32, Line> = BTreeMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let digits = key.find(|c: char| c.is_ascii_digit());
        let (name, number) = key.split_at(digits.unwrap_or(key.len()));
        let Ok(number) = number.parse() else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "file" => lines.entry(number).or_default().target = value.into(),
            "title" => lines.entry(number).or_default().title = value.into(),
            "length" => lines.entry(number).or_default().length = value.parse().ok(),
            _ => {}
        }
    }
    Lines {
        lines: lines.into_values().collect(),
        ..Lines::default()
    }
}

fn cue(text: &str) -> Lines {
    let mut found = Lines::default();
    let mut artist = String::new();
    // Discs can also hold data. Its files are of no use to us.
    let (mut file, mut is_sound) = (String::new(), false);
    let mut song: Option<Line> = None;
    for line in text.lines().map(str::trim) {
        let (word, rest) = line.split_once([' ', '\t']).unwrap_or((line, ""));
        let rest = rest.trim();
        let value = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().unwrap_or_default(),
            None => rest,
        };
        match (word.to_ascii_uppercase().as_str(), &mut song) {
            ("FILE", _) => {
                let kind = rest.rsplit([' ', '\t']).next().unwrap_or_default();
                is_sound = !["BINARY", "MOTOROLA"].contains(&kind.to_ascii_uppercase().as_str());
                // The kind belongs to the name only if there are no quotes.
                file = match rest.starts_with('"') {
                    true => value.into(),
                    false => rest.strip_suffix(kind).unwrap_or(rest).trim_end().into(),
                };
            }
            ("TRACK", song) => {
                let is_song = rest.to_ascii_uppercase().ends_with("AUDIO");
                *song = is_song.then(Line::default);
            }
            ("TITLE", Some(song)) => song.title = value.into(),
            ("TITLE", None) if found.lines.is_empty() => found.title = value.into(),
            // On an album of one artist, the name would only repeat in every line.
            ("PERFORMER", Some(song)) if value != artist => song.artist = value.into(),
            ("PERFORMER", None) if found.lines.is_empty() => artist = value.into(),
            ("INDEX", Some(line)) => {
                let (number, time) = rest.split_once([' ', '\t']).unwrap_or_default();
                // Index 0 is the silence before a song, which belongs to the one before.
                if number.parse() != Ok(1) {
                    continue;
                }
                let Some(time) = cue_time(time).filter(|_| is_sound) else {
                    continue;
                };
                (line.start, line.target) = (time, file.clone());
                if let Some(last) = found.lines.last_mut()
                    && last.target == file
                    && last.start < time
                {
                    (last.end, last.length) = (Some(time), Some(time - last.start));
                }
                found.lines.extend(song.take());
                // What follows belongs to a song that is already in the list.
                song = Some(Line::default());
            }
            _ => {}
        }
    }
    found
}

/// Reads minutes, seconds and frames, such as 04:12:37.
fn cue_time(text: &str) -> Option<f64> {
    let mut parts = text.trim().split(':').map(|part| part.parse::<u32>().ok());
    let mut next = || parts.next().flatten().map(f64::from);
    Some(next()? * 60.0 + next()? + next()? / CUE_FRAMES)
}

/// A tag, and the text between it and the next one.
struct Tag<'a> {
    /// In lower case. Starts with a slash if it ends something.
    name: String,
    inside: &'a str,
    after: &'a str,
}

fn tags(text: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            rest = &rest[rest.find('<')?..];
            if let Some(comment) = rest.strip_prefix("<!--") {
                rest = &comment[comment.find("-->")?..];
                continue;
            }
            // Values may contain anything between their quotes.
            let mut quote = None;
            let end = rest.find(|letter| {
                match (quote, letter) {
                    (None, '"' | '\'') => quote = Some(letter),
                    (Some(open), _) if open == letter => quote = None,
                    _ => {}
                }
                letter == '>' && quote.is_none()
            })?;
            let inside = &rest[1..end];
            rest = &rest[end + 1..];
            let name_end = inside.find(|c: char| c.is_whitespace());
            let (name, inside) = inside.split_at(name_end.unwrap_or(inside.len()));
            // Some programs put a prefix such as `ns:` before every name.
            let (slash, name) = match name.strip_prefix('/') {
                Some(name) => ("/", name),
                None => ("", name.trim_end_matches('/')),
            };
            let name = name.rsplit(':').next().unwrap_or_default();
            return Some(Tag {
                name: format!("{slash}{}", name.to_ascii_lowercase()),
                inside,
                after: &rest[..rest.find('<').unwrap_or(rest.len())],
            });
        }
    })
}

impl Tag<'_> {
    /// The value of an attribute.
    fn get(&self, wanted: &str) -> Option<String> {
        let mut rest = self.inside;
        while let Some((name, after)) = rest.split_once('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| ['"', '\''].contains(c));
            let (value, others) = match quote {
                Some(quote) => after[1..].split_once(quote)?,
                None => after.split_once(char::is_whitespace).unwrap_or((after, "")),
            };
            if name.trim().eq_ignore_ascii_case(wanted) {
                return Some(plain(value));
            }
            rest = others;
        }
        None
    }

    fn text(&self) -> String {
        plain(self.after)
    }
}

/// Replaces letters written as `&amp;`. People forget that in playlists, so a lone `&` stays.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        let (letter, length) = text::entity(rest).unwrap_or(('&', 1));
        plain.push(letter);
        rest = &rest[length..];
    }
    plain + rest
}

/// All formats with tags: xspf, asx, and wpl and zpl, which are the same. Many asx files are not
/// correct XML, so this must not expect it.
fn marked(text: &str) -> Lines {
    let mut found = Lines::default();
    let mut song: Option<Line> = None;
    let milliseconds = |text: String| Some(text.trim().parse::<f64>().ok()? / 1000.0);
    for tag in tags(text) {
        match (tag.name.as_str(), &mut song) {
            ("media", _) => found.lines.push(Line {
                target: tag.get("src").unwrap_or_default(),
                title: tag.get("trackTitle").unwrap_or_default(),
                artist: tag.get("trackArtist").unwrap_or_default(),
                length: tag.get("duration").and_then(milliseconds),
                ..Line::default()
            }),
            ("track" | "entry", song) => *song = Some(Line::default()),
            ("/track" | "/entry", song) => found.lines.extend(song.take()),
            ("title", Some(song)) => song.title = tag.text(),
            ("title", None) if found.lines.is_empty() => found.title = tag.text(),
            ("creator" | "author", Some(song)) => song.artist = tag.text(),
            // Several are different places for the same thing. The first one is the best.
            ("location", Some(song)) if song.target.is_empty() => {
                (song.target, song.is_address) = (tag.text(), true);
            }
            ("ref", Some(song)) if song.target.is_empty() => {
                song.target = tag.get("href").unwrap_or_default();
            }
            ("duration", Some(song)) => {
                song.length = match tag.get("value") {
                    Some(time) => clock(&time),
                    None => milliseconds(tag.text()),
                };
            }
            _ => {}
        }
    }
    found
}

/// Reads a time such as 1:02:03.5 or 02:03.
fn clock(text: &str) -> Option<f64> {
    let mut time = 0.0;
    for part in text.trim().split(':') {
        time = time * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(time)
}

fn strip_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let (start, rest) = text.split_at_checked(word.len())?;
    start.eq_ignore_ascii_case(word).then_some(rest)
}

/// Makes one line of it, without what can't be seen.
fn clean(text: &str) -> String {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

enum Place {
    File(PathBuf),
    Internet,
    Nowhere,
}

/// Finds out what an entry means. Paths count from the folder of the playlist.
fn locate(line: &Line, folder: &Path) -> Place {
    let target = line.target.trim();
    let mut found = target.to_string();
    let scheme = target.split_once(':').map(|(scheme, _)| scheme);
    // One letter is a drive.
    let scheme = scheme.filter(|scheme| {
        scheme.len() > 1
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    });
    if let Some(rest) = strip_word(target, "file:") {
        let rest = match rest.strip_prefix("//") {
            None => rest.into(),
            Some(rest) => match strip_word(rest, "localhost/") {
                Some(rest) => format!("/{rest}"),
                None if rest.starts_with(['/', '\\']) => rest.into(),
                // The name of another computer.
                None => format!("//{rest}"),
            },
        };
        found = decode_address(&rest).unwrap_or(rest);
        // As in `/C:/Music`.
        if found.as_bytes().get(2) == Some(&b':') {
            found.remove(0);
        }
    } else if scheme.is_some_and(|scheme| target[scheme.len()..].starts_with("://")) {
        return Place::Internet;
    } else if line.is_address {
        found = decode_address(&found).unwrap_or(found);
    }
    if found.is_empty() || found.contains('\0') {
        return Place::Nowhere;
    }
    // Most playlists come from Windows.
    if MAIN_SEPARATOR == '/' {
        found = found.replace('\\', "/");
    }
    let place = |path: &str| {
        let path = folder.join(path);
        std::path::absolute(&path).unwrap_or(path)
    };
    let mut path = place(&found);
    // These are devices, not files, and reading them may never end.
    if let Some(Component::Prefix(prefix)) = path.components().next()
        && matches!(prefix.kind(), Prefix::DeviceNS(_) | Prefix::Verbatim(_))
    {
        return Place::Nowhere;
    }
    // Some programs write paths like addresses.
    if found.contains('%')
        && !path.exists()
        && let Some(other) = decode_address(&found).map(|found| place(&found))
        && other.exists()
    {
        path = other;
    }
    Place::File(path)
}

/// Replaces `%20` with a space and so on. Nothing if that makes no text.
fn decode_address(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((first, others)) = rest.split_first() {
        rest = others;
        let digits = others.get(..2).filter(|_| *first == b'%');
        let digits = digits.and_then(|digits| std::str::from_utf8(digits).ok());
        let digits = digits.filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()));
        match digits.and_then(|digits| u8::from_str_radix(digits, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                rest = &others[2..];
            }
            None => bytes.push(*first),
        }
    }
    String::from_utf8(bytes).ok()
}

/// Cue sheets often name the wav file that was compressed later.
fn find_sound(path: PathBuf) -> PathBuf {
    if path.exists() {
        return path;
    }
    let extensions = formats::extensions(Some(Kind::Audio)).into_iter();
    let mut others = extensions.map(|extension| path.with_extension(extension));
    others.find(|other| other.exists()).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    const M3U: &str = "#EXTM3U\n#PLAYLIST:Low Tide\n#EXTINF:221,Paper Harbour - Moorings\n\
                       ..\\Low Tide\\01 Moorings.flac\n\n# a note\n\
                       #EXTINF:-1 logo=\"a,b\",Slack Water, live\nC:\\Music\\02.mp3\n03.mp3\n\
                       http://example.com/live\n";
    const PLS: &str = "[playlist]\r\nNumberOfEntries=2\r\nFile2=b.mp3\r\nFile10=c.mp3\r\n\
                       Title2=Two = 2\r\nLength2=-1\r\nfile1=a.mp3\r\nTitle1=One\r\nLength1=60\r\n\
                       Version=2\r\n";
    const XSPF: &str = "<?xml version=\"1.0\"?>\n<!-- <track><location>no.mp3</location></track> -->\n\
                        <playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\"><title>Low &amp; high\n\
                        </title><trackList><track><location>My%20songs/100%25%20%C3%A9.flac</location>\
                        <location>http://example.com/a</location><title>Neap</title>\
                        <creator>Paper Harbour</creator><duration>302500</duration></track>\
                        <track><title>Nothing</title></track></trackList></playlist>";
    const WPL: &str = "<?wpl version=\"1.0\"?>\r\n<smil><head><meta name=\"ItemCount\" content=\"2\"/>\
                       <title>Evening</title></head><body><seq>\
                       <media src=\"a &gt; b.mp3\" albumTitle=\"src=x\" tid=\"{1}\"/>\r\n\
                       <media src='c.wma' trackTitle=\"Tom &amp; Ann's\" trackArtist=\"Fog\" \
                       duration=\"240000\"/></seq></body></smil>";
    const ASX: &str = "<ASX Version=\"3.0\"><Title>News</title>\n<Entry><REF HREF=\"R&B.wma\" />\
                       <Ref href=\"other.wma\"><Duration value=\"00:03:20.5\"/><AUTHOR>Fog</author>\
                       <title>Tide</Title></entry><entryref href=\"more.asx\"/>\
                       <entry><ref href=mms://example.com/x></entry></ASX>";
    const CUE: &str = "REM DATE 1999\nPERFORMER \"Paper Harbour\"\nTITLE \"Low Tide\"\n\
                       FILE \"Low Tide.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Moorings\"\n\
                       PERFORMER \"Paper Harbour\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n\
                       TITLE \"Slack Water\"\n    PERFORMER \"Fog\"\n    INDEX 00 03:39:00\n\
                       INDEX 01 03:41:15\n    INDEX 02 04:00:00\nFILE bonus track.wav WAVE\n\
                       TRACK 03 AUDIO\n    INDEX 01 00:02:00\nFILE \"data.bin\" BINARY\n\
                       TRACK 04 MODE1/2352\n    INDEX 01 00:00:00\n";

    /// Reads a playlist that lies in a folder of its own.
    fn open(name: &str, text: &str) -> Result<Playlist, String> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = format!("medium-playlist-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(name);
        std::fs::write(&file, text).unwrap();
        let mut playlist = read(&file);
        std::fs::remove_dir_all(&folder).unwrap();
        // Only what comes after the folder matters.
        if let Ok(playlist) = &mut playlist {
            for entry in &mut playlist.entries {
                if let Ok(rest) = entry.path.strip_prefix(&folder) {
                    entry.path = rest.into();
                }
            }
        }
        playlist
    }

    fn entry(path: &str, title: &str, length: f64) -> Entry {
        Entry {
            title: (!title.is_empty()).then(|| title.into()),
            length: (length > 0.0).then_some(length),
            ..Entry::file(path.into())
        }
    }

    #[test]
    fn reads_every_format() {
        let playlist = open("evening.m3u8", M3U).unwrap();
        let names: Vec<_> = playlist.entries.iter().map(Entry::name).collect();
        let expected = ["Paper Harbour - Moorings", "Slack Water, live", "03"];
        assert_eq!(names, expected);
        assert_eq!((playlist.name.as_str(), playlist.left_out), ("Low Tide", 1));
        assert!(
            playlist.entries[0]
                .path
                .ends_with("Low Tide/01 Moorings.flac")
        );
        assert_eq!(playlist.entries[0].length, Some(221.0));
        assert_eq!(playlist.entries[1].length, None);

        let playlist = open("two.pls", PLS).unwrap();
        let expected = [
            entry("a.mp3", "One", 60.0),
            entry("b.mp3", "Two = 2", 0.0),
            entry("c.mp3", "", 0.0),
        ];
        assert_eq!(playlist.name, "two");
        assert_eq!(playlist.entries, expected);

        let playlist = open("list.xspf", XSPF).unwrap();
        let path = "My songs/100% é.flac";
        let expected = [entry(path, "Paper Harbour - Neap", 302.5)];
        assert_eq!(playlist.name, "Low & high");
        assert_eq!(playlist.entries, expected);

        let expected = [
            entry("a > b.mp3", "", 0.0),
            entry("c.wma", "Fog - Tom & Ann's", 240.0),
        ];
        // The extension doesn't matter.
        for name in ["a.wpl", "a.zpl", "a.m3u"] {
            let playlist = open(name, WPL).unwrap();
            assert_eq!(playlist.name, "Evening");
            assert_eq!(playlist.entries, expected);
        }

        let playlist = open("news.asx", ASX).unwrap();
        assert_eq!((playlist.name.as_str(), playlist.left_out), ("News", 1));
        assert_eq!(playlist.entries, [entry("R&B.wma", "Fog - Tide", 200.5)]);
    }

    #[test]
    fn a_cue_sheet_divides_a_file_into_songs() {
        let playlist = open("tide.cue", CUE).unwrap();
        assert_eq!(playlist.name, "Low Tide");
        let second = 3.0 * 60.0 + 41.0 + 15.0 / 75.0;
        let expected = [
            Entry {
                end: Some(second),
                ..entry("Low Tide.wav", "Moorings", second)
            },
            Entry {
                start: second,
                ..entry("Low Tide.wav", "Fog - Slack Water", 0.0)
            },
            Entry {
                start: 2.0,
                ..entry("bonus track.wav", "", 0.0)
            },
        ];
        assert_eq!(playlist.entries, expected);
    }

    #[test]
    fn finds_the_file_of_a_cue_sheet_under_another_extension() {
        let folder = std::env::temp_dir().join(format!("medium-cue-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Low Tide.flac"), "").unwrap();
        std::fs::write(folder.join("tide.cue"), CUE).unwrap();
        let playlist = read(&folder.join("tide.cue"));
        std::fs::remove_dir_all(&folder).unwrap();
        let paths = playlist.unwrap().entries.into_iter().map(|e| e.path);
        let names = ["Low Tide.flac", "Low Tide.flac", "bonus track.wav"];
        assert!(paths.eq(names.map(|name| folder.join(name))));
    }

    #[test]
    fn says_why_there_is_nothing_to_play() {
        for (name, text, part) in [
            ("a.m3u", "", "nothing in this playlist"),
            ("a.m3u", "#EXTM3U\n", "nothing in this playlist"),
            ("a.m3u", "a.m3u\nb.PLS\n", "nothing in this playlist"),
            (
                "a.m3u",
                "HTTPS://example.com/a.mp3",
                "only internet addresses",
            ),
            (
                "a.m3u8",
                "#EXTM3U\n#EXT-X-TARGETDURATION:9\na.ts",
                "video stream",
            ),
            ("a.wpl", "<smil><body><seq><smartPlaylist/>", "automatic"),
            (
                "a.cue",
                "FILE \"a.bin\" BINARY\nTRACK 01 AUDIO\nINDEX 01 0:0:0",
                "nothing",
            ),
        ] {
            let problem = open(name, text).unwrap_err();
            assert!(problem.contains(part), "{name}: {problem}");
        }
        assert!(
            read(Path::new("no such.m3u"))
                .unwrap_err()
                .contains("exist")
        );
    }

    #[test]
    fn understands_addresses_of_files() {
        let folder = std::path::absolute("music").unwrap();
        let find = |target: &str, is_address| {
            let line = Line {
                target: target.into(),
                is_address,
                ..Line::default()
            };
            match locate(&line, &folder) {
                Place::File(path) => path,
                Place::Internet => "internet".into(),
                Place::Nowhere => "nowhere".into(),
            }
        };
        let song = std::path::absolute("/music/a b.mp3").unwrap();
        let address = song
            .to_str()
            .unwrap()
            .replace('\\', "/")
            .replace(' ', "%20");
        let address = address.trim_start_matches('/');
        for start in ["file:///", "FILE://localhost/", "file:/"] {
            assert_eq!(find(&format!("{start}{address}"), false), song);
        }
        assert_eq!(find("a%20b.mp3", true), folder.join("a b.mp3"));
        assert_eq!(find("a%20b.mp3", false), folder.join("a%20b.mp3"));
        assert_eq!(find("100%.mp3", true), folder.join("100%.mp3"));
        assert_eq!(find("%FF.mp3", true), folder.join("%FF.mp3"));
        assert_eq!(
            find("Live: a.mp3", false).file_name().unwrap(),
            "Live: a.mp3"
        );
        assert_eq!(find("rtsp://example.com/a", true), Path::new("internet"));
        assert_eq!(find("", true), Path::new("nowhere"));
        if MAIN_SEPARATOR == '\\' {
            assert_eq!(find(r"\\.\pipe\a", false), Path::new("nowhere"));
            assert_eq!(
                find("file://nas/a%20b.mp3", false),
                Path::new(r"\\nas\a b.mp3")
            );
        }
    }

    /// Cuts and changes real playlists in many ways. Nothing may panic or take long.
    #[test]
    fn survives_damaged_files() {
        let mut state = 1u32;
        let mut random = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize % below
        };
        let odd = [
            "\"", "<", ">", "=", "&", "%", ":", "é", "\0", "\n", "#EXTINF:", "FILE ", "<!--",
        ];
        for text in [M3U, PLS, XSPF, WPL, ASX, CUE] {
            let letters: Vec<char> = text.chars().collect();
            for _ in 0..2000 {
                let mut damaged = letters.clone();
                for _ in 0..random(4) {
                    let at = random(damaged.len());
                    damaged.splice(at..at, odd[random(odd.len())].chars());
                }
                let start = random(damaged.len() / 2);
                let end = start + random(damaged.len() - start);
                let damaged: String = damaged[start..end].iter().collect();
                for is_sheet in [true, false] {
                    let lines = parse(&damaged, is_sheet).unwrap_or_default();
                    for line in lines.lines {
                        assert!(line.start >= 0.0 && line.end.is_none_or(|e| e > line.start));
                        decode_address(&line.target);
                        clean(&line.title);
                    }
                }
            }
        }
    }
}
