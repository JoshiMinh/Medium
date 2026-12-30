// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What a picture file says about itself: the Exif notes of the camera, its size in pixels and in
//! bytes. Only the file is read. A place stays a pair of numbers, which nobody looks up.

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::{LARGEST_SIDE, thumbnail};

/// What something is called and what it says.
pub type Row = (&'static str, String);

/// Exif notes are far smaller than this.
const MOST_NOTES: u32 = 1 << 20;

/// No list of real notes has this many entries.
const MOST_ENTRIES: u16 = 1024;

/// The most bytes of one value that are read. Names are far shorter.
const MOST_VALUE: u64 = 256;

/// The lines about a picture. What the file doesn't say is left out. `shown` is the size of the
/// picture as it is on the screen, upright.
pub fn rows(path: &Path, shown: (u32, u32)) -> Vec<Row> {
    let mut rows = File::open(path)
        .ok()
        .and_then(|file| camera(BufReader::new(file)))
        .unwrap_or_default();
    let (width, height) = stored_size(path, shown);
    rows.push(("Size", format!("{width} × {height} pixels")));
    if let Ok(file) = std::fs::metadata(path) {
        rows.push(("File size", bytes(file.len())));
    }
    rows
}

/// A picture that was too large for the screen is shown smaller than its file says.
fn stored_size(path: &Path, shown: (u32, u32)) -> (u32, u32) {
    if shown.0.max(shown.1) < LARGEST_SIDE {
        return shown;
    }
    let Ok((width, height)) = image::image_dimensions(path) else {
        return shown;
    };
    // It may have been turned upright.
    match (width >= height) == (shown.0 >= shown.1) {
        true => (width, height),
        false => (height, width),
    }
}

fn bytes(count: u64) -> String {
    let mut size = count as f64;
    for unit in ["bytes", "KB", "MB", "GB"] {
        if size < 1023.95 || unit == "GB" {
            return match unit {
                "bytes" => format!("{count} {unit}"),
                _ => format!("{size:.1} {unit}"),
            };
        }
        size /= 1024.0;
    }
    unreachable!("the last unit takes every size")
}

/// Finds the notes in a file and reads them.
fn camera(mut file: impl Read + Seek) -> Option<Vec<Row>> {
    let mut start = [0; 12];
    file.read_exact(&mut start).ok()?;
    file.rewind().ok()?;
    let notes = match &start {
        [0xFF, 0xD8, ..] => thumbnail::read_start(&mut file)?.exif?,
        [0x89, b'P', b'N', b'G', ..] => png_notes(&mut file)?,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => webp_notes(&mut file)?,
        // The file itself has the form of the notes.
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => return read_notes(file),
        _ => return None,
    };
    read_notes(Cursor::new(notes))
}

fn png_notes(file: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(8)).ok()?;
    // Large files are cut into many parts. This is far more than any has.
    for _ in 0..1 << 20 {
        let mut head = [0; 8];
        file.read_exact(&mut head).ok()?;
        let [a, b, c, d, kind @ ..] = head;
        let length = u32::from_be_bytes([a, b, c, d]);
        match &kind {
            b"eXIf" => return part(file, length),
            b"IEND" => return None,
            // A checksum follows each part.
            _ => file.seek_relative(i64::from(length) + 4).ok()?,
        }
    }
    None
}

fn webp_notes(file: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(12)).ok()?;
    for _ in 0..1 << 20 {
        let mut head = [0; 8];
        file.read_exact(&mut head).ok()?;
        let [kind @ .., a, b, c, d] = head;
        let length = u32::from_le_bytes([a, b, c, d]);
        if &kind == b"EXIF" {
            let notes = part(file, length)?;
            // Some programs keep the heading that JPEG files have.
            let bare = notes.strip_prefix(b"Exif\0\0");
            return Some(bare.map(<[u8]>::to_vec).unwrap_or(notes));
        }
        // Parts start at even places.
        let length = i64::from(length);
        file.seek_relative(length + (length & 1)).ok()?;
    }
    None
}

fn part(file: &mut impl Read, length: u32) -> Option<Vec<u8>> {
    if length > MOST_NOTES {
        return None;
    }
    let mut data = vec![0; length as usize];
    file.read_exact(&mut data).ok()?;
    Some(data)
}

/// Notes in the form of a TIFF file, which may be damaged in any way.
struct Notes<R> {
    file: R,
    little: bool,
}

/// An entry of a list: its tag, the kind of its values, how many there are, and either they
/// themselves or where they are.
struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    value: [u8; 4],
}

/// The entries of one list.
#[derive(Default)]
struct List(Vec<Entry>);

impl List {
    fn find(&self, tag: u16) -> Option<&Entry> {
        self.0.iter().find(|entry| entry.tag == tag)
    }
}

/// Kinds of values.
const TEXT: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const FRACTION: u16 = 5;

impl<R: Read + Seek> Notes<R> {
    fn short(&self, bytes: [u8; 2]) -> u16 {
        match self.little {
            true => u16::from_le_bytes(bytes),
            false => u16::from_be_bytes(bytes),
        }
    }

    fn long(&self, bytes: [u8; 4]) -> u32 {
        match self.little {
            true => u32::from_le_bytes(bytes),
            false => u32::from_be_bytes(bytes),
        }
    }

    fn list(&mut self, at: u32) -> Option<List> {
        self.file.seek(SeekFrom::Start(at.into())).ok()?;
        let mut count = [0; 2];
        self.file.read_exact(&mut count).ok()?;
        let count = self.short(count);
        if count > MOST_ENTRIES {
            return None;
        }
        let mut data = vec![0; usize::from(count) * 12];
        self.file.read_exact(&mut data).ok()?;
        let entries = data.as_chunks::<12>().0.iter().map(|entry| {
            let [a, b, c, d, e, f, g, h, value @ ..] = *entry;
            Entry {
                tag: self.short([a, b]),
                kind: self.short([c, d]),
                count: self.long([e, f, g, h]),
                value,
            }
        });
        Some(List(entries.collect()))
    }

    /// The list that an entry of another one points to.
    fn inner(&mut self, list: &List, tag: u16) -> List {
        let at = list.find(tag).and_then(|entry| self.number(entry));
        at.and_then(|at| self.list(at)).unwrap_or_default()
    }

    /// The bytes of the values of an entry, at most `MOST_VALUE` of them.
    fn data(&mut self, entry: &Entry) -> Option<Vec<u8>> {
        let each = match entry.kind {
            TEXT => 1,
            SHORT => 2,
            LONG => 4,
            FRACTION => 8,
            _ => return None,
        };
        let length = u64::from(entry.count) * each;
        let mut data = vec![0; length.min(MOST_VALUE) as usize];
        match length <= 4 {
            true => {
                let count = data.len();
                data.copy_from_slice(&entry.value[..count]);
            }
            false => {
                let at = self.long(entry.value);
                self.file.seek(SeekFrom::Start(at.into())).ok()?;
                self.file.read_exact(&mut data).ok()?;
            }
        }
        Some(data)
    }

    fn text(&mut self, list: &List, tag: u16) -> Option<String> {
        let entry = list.find(tag).filter(|entry| entry.kind == TEXT)?;
        let data = self.data(entry)?;
        let text = data.split(|byte| *byte == 0).next()?;
        let text = String::from_utf8_lossy(text);
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let text = text.trim();
        (!text.is_empty()).then(|| text.into())
    }

    /// The first value of a whole number.
    fn number(&mut self, entry: &Entry) -> Option<u32> {
        let data = self.data(entry)?;
        match entry.kind {
            SHORT => Some(self.short(*data.first_chunk()?).into()),
            LONG => Some(self.long(*data.first_chunk()?)),
            _ => None,
        }
    }

    /// The fractions of an entry. None if one of them is divided by zero.
    fn fractions(&mut self, list: &List, tag: u16) -> Option<Vec<f64>> {
        let entry = list.find(tag).filter(|entry| entry.kind == FRACTION)?;
        let data = self.data(entry)?;
        let fraction = |bytes: &[u8; 8]| {
            let [a, b, c, d, e, f, g, h] = *bytes;
            let below = self.long([e, f, g, h]);
            (below != 0).then(|| f64::from(self.long([a, b, c, d])) / f64::from(below))
        };
        data.as_chunks::<8>().0.iter().map(fraction).collect()
    }

    /// A fraction above zero.
    fn amount(&mut self, list: &List, tag: u16) -> Option<f64> {
        let first = self.fractions(list, tag)?.first().copied()?;
        (first > 0.0).then_some(first)
    }

    /// Degrees, minutes and seconds as one number of degrees, with the letter of their side.
    fn degrees(
        &mut self,
        list: &List,
        (value, side): (u16, u16),
        sides: [&str; 2],
        most: f64,
    ) -> Option<(f64, String)> {
        let side = self.text(list, side)?.to_ascii_uppercase();
        let parts = self.fractions(list, value)?;
        let [degrees, minutes, seconds] = parts[..] else {
            return None;
        };
        let degrees = degrees + minutes / 60.0 + seconds / 3600.0;
        (sides.contains(&side.as_str()) && degrees <= most).then_some((degrees, side))
    }
}

fn read_notes(mut file: impl Read + Seek) -> Option<Vec<Row>> {
    let mut start = [0; 8];
    file.read_exact(&mut start).ok()?;
    let [a, b, c, d, first @ ..] = start;
    let little = match &[a, b, c, d] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let mut notes = Notes { file, little };
    let first = notes.long(first);
    let main = notes.list(first)?;
    let exposure = notes.inner(&main, 0x8769);
    let gps = notes.inner(&main, 0x8825);
    let mut rows = Vec::new();
    let mut add = |label, value: Option<String>| rows.extend(value.map(|value| (label, value)));

    let maker = notes.text(&main, 0x010F);
    let model = notes.text(&main, 0x0110);
    add("Camera", named(maker, model));
    let maker = notes.text(&exposure, 0xA433);
    let model = notes.text(&exposure, 0xA434);
    add("Lens", named(maker, model));
    add(
        "Exposure time",
        notes.amount(&exposure, 0x829A).map(seconds),
    );
    let aperture = notes.amount(&exposure, 0x829D);
    add("Aperture", aperture.map(|n| format!("f/{}", short(n))));
    let iso = exposure.find(0x8827).and_then(|entry| notes.number(entry));
    let iso = iso.filter(|iso| *iso > 0);
    add("ISO", iso.map(|iso| iso.to_string()));
    let focal = notes.amount(&exposure, 0x920A);
    add("Focal length", focal.map(|mm| format!("{} mm", short(mm))));
    // When it was taken, or else when it was made into a file. Not when it was last changed.
    let taken = notes.text(&exposure, 0x9003);
    let taken = taken.and_then(|text| date(&text));
    let taken = taken.or_else(|| date(&notes.text(&exposure, 0x9004)?));
    add("Taken", taken);
    let latitude = notes.degrees(&gps, (2, 1), ["N", "S"], 90.0);
    let longitude = notes.degrees(&gps, (4, 3), ["E", "W"], 180.0);
    // Cameras without a fix may write zeros.
    let place = latitude.zip(longitude).filter(|(a, b)| a.0 + b.0 > 0.0);
    let place = place.map(|((north, n), (east, e))| format!("{north:.5}° {n}, {east:.5}° {e}"));
    add("Place", place);
    Some(rows)
}

/// The name of a camera or lens. Many names start with that of their maker already.
fn named(maker: Option<String>, model: Option<String>) -> Option<String> {
    let Some(model) = model else {
        return maker;
    };
    let first = maker.as_deref().and_then(|m| m.split_whitespace().next());
    let is_in = first.is_none_or(|first| model.to_lowercase().starts_with(&first.to_lowercase()));
    Some(match maker {
        Some(maker) if !is_in => format!("{maker} {model}"),
        _ => model,
    })
}

/// A number with one place after the point, if it needs one.
fn short(number: f64) -> String {
    let text = format!("{number:.1}");
    text.strip_suffix(".0").map(str::to_string).unwrap_or(text)
}

/// Short times are written as cameras do, as one part of a second.
fn seconds(time: f64) -> String {
    match time < 0.3 {
        true => format!("1/{:.0} s", 1.0 / time),
        false => format!("{} s", short(time)),
    }
}

/// Exif writes "2024:03:09 14:05:06", and zeros or spaces if it doesn't know.
fn date(text: &str) -> Option<String> {
    let (day, time) = text.split_once(' ')?;
    let numbers = |text: &str, lengths: [usize; 3]| {
        let mut parts = text.split(':');
        let mut next = |length| {
            let part = parts.next()?;
            let is_number = part.len() == length && part.bytes().all(|b| b.is_ascii_digit());
            is_number.then(|| part.parse::<u32>().ok())?
        };
        let found = [next(lengths[0])?, next(lengths[1])?, next(lengths[2])?];
        parts.next().is_none().then_some(found)
    };
    let [year, month, day] = numbers(day, [4, 2, 2])?;
    let [hour, minute, second] = numbers(time, [2, 2, 2])?;
    let is_real = year > 0
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second <= 60;
    is_real.then(|| format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value to put into notes.
    enum Value<'a> {
        Text(&'a str),
        Short(u16),
        Long(u32),
        Fractions(&'a [(u32, u32)]),
    }
    use Value::{Fractions, Long, Short, Text};

    /// Builds notes: the first list with the camera, then those it points to.
    fn notes(little: bool, lists: [&[(u16, Value)]; 3]) -> Vec<u8> {
        let short = |v: u16| match little {
            true => v.to_le_bytes(),
            false => v.to_be_bytes(),
        };
        let long = |v: u32| match little {
            true => v.to_le_bytes(),
            false => v.to_be_bytes(),
        };
        let size = |entries: usize| 2 + 12 * entries as u32 + 4;
        let first = lists[0].len() + 2;
        let exposure_at = 8 + size(first);
        let gps_at = exposure_at + size(lists[1].len());
        let data_at = gps_at + size(lists[2].len());
        let mut file = if little { *b"II*\0" } else { *b"MM\0*" }.to_vec();
        file.extend(long(8));
        let mut data = Vec::new();
        let pointers = [(0x8769, Long(exposure_at)), (0x8825, Long(gps_at))];
        let all = [
            lists[0].iter().chain(&pointers).collect::<Vec<_>>(),
            lists[1].iter().collect(),
            lists[2].iter().collect(),
        ];
        for list in all {
            file.extend(short(list.len() as u16));
            for (tag, value) in list {
                let (kind, count, mut bytes) = match value {
                    Text(text) => (TEXT, text.len() + 1, [text.as_bytes(), &[0]].concat()),
                    Short(v) => (SHORT, 1, short(*v).to_vec()),
                    Long(v) => (LONG, 1, long(*v).to_vec()),
                    Fractions(all) => {
                        let bytes = all.iter().flat_map(|(a, b)| [long(*a), long(*b)]);
                        (FRACTION, all.len(), bytes.flatten().collect())
                    }
                };
                file.extend(short(*tag));
                file.extend(short(kind));
                file.extend(long(count as u32));
                if bytes.len() <= 4 {
                    bytes.resize(4, 0);
                    file.extend(bytes);
                } else {
                    file.extend(long(data_at + data.len() as u32));
                    data.extend(bytes);
                }
            }
            file.extend(long(0));
        }
        file.extend(data);
        file
    }

    fn full(little: bool) -> Vec<u8> {
        notes(
            little,
            [
                &[(0x010F, Text("Canon")), (0x0110, Text("Canon EOS R6"))],
                &[
                    (0x829A, Fractions(&[(1, 250)])),
                    (0x829D, Fractions(&[(28, 10)])),
                    (0x8827, Short(400)),
                    (0x9003, Text("2024:03:09 14:05:06")),
                    (0x920A, Fractions(&[(50, 1)])),
                    (0xA433, Text("Sigma")),
                    (0xA434, Text("35mm F1.4")),
                ],
                &[
                    (1, Text("N")),
                    (2, Fractions(&[(51, 1), (30, 1), (36, 1)])),
                    (3, Text("W")),
                    (4, Fractions(&[(0, 1), (7, 1), (30, 1)])),
                ],
            ],
        )
    }

    fn expected() -> Vec<Row> {
        [
            ("Camera", "Canon EOS R6"),
            ("Lens", "Sigma 35mm F1.4"),
            ("Exposure time", "1/250 s"),
            ("Aperture", "f/2.8"),
            ("ISO", "400"),
            ("Focal length", "50 mm"),
            ("Taken", "2024-03-09 14:05:06"),
            ("Place", "51.51000° N, 0.12500° W"),
        ]
        .map(|(label, value)| (label, value.to_string()))
        .to_vec()
    }

    fn jpeg(notes: &[u8]) -> Vec<u8> {
        let mut file = vec![0xFF, 0xD8, 0xFF, 0xE1];
        file.extend((notes.len() as u16 + 8).to_be_bytes());
        file.extend(b"Exif\0\0");
        file.extend(notes);
        file.extend([0xFF, 0xC0, 0, 17, 8, 0, 4, 0, 6]);
        file
    }

    fn png(notes: &[u8]) -> Vec<u8> {
        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, data) in [(b"IDAT", &[1, 2, 3][..]), (b"eXIf", notes), (b"IEND", &[])] {
            file.extend((data.len() as u32).to_be_bytes());
            file.extend(kind);
            file.extend(data);
            file.extend([0; 4]);
        }
        file
    }

    fn webp(notes: &[u8]) -> Vec<u8> {
        let mut file = b"RIFF\0\0\0\0WEBP".to_vec();
        for (kind, data) in [(b"VP8 ", &[1, 2, 3][..]), (b"EXIF", notes)] {
            file.extend(kind);
            file.extend((data.len() as u32).to_le_bytes());
            file.extend(data);
            file.resize(file.len() + data.len() % 2, 0);
        }
        file
    }

    fn read(file: &[u8]) -> Option<Vec<Row>> {
        camera(Cursor::new(file))
    }

    #[test]
    fn camera_notes_are_read_from_each_kind_of_file() {
        for little in [true, false] {
            let notes = full(little);
            let headed = [&b"Exif\0\0"[..], &notes].concat();
            for file in [
                jpeg(&notes),
                png(&notes),
                webp(&notes),
                webp(&headed),
                notes.clone(),
            ] {
                assert_eq!(read(&file), Some(expected()));
            }
        }
    }

    #[test]
    fn what_is_missing_or_wrong_is_left_out() {
        let empty = notes(true, [&[], &[], &[]]);
        assert_eq!(read(&jpeg(&empty)), Some(Vec::new()));
        let wrong = notes(
            true,
            [
                &[(0x0110, Text("   "))],
                &[
                    (0x829A, Fractions(&[(1, 0)])),
                    (0x829D, Fractions(&[(0, 1)])),
                    (0x8827, Short(0)),
                    (0x9003, Text("0000:00:00 00:00:00")),
                    (0x920A, Text("50")),
                ],
                &[
                    (1, Text("N")),
                    (2, Fractions(&[(200, 1), (0, 1), (0, 1)])),
                    (3, Text("W")),
                    (4, Fractions(&[(1, 1), (0, 1), (0, 1)])),
                ],
            ],
        );
        assert_eq!(read(&wrong), Some(Vec::new()));
        assert_eq!(read(b"not a picture at all"), None);
        assert_eq!(read(b""), None);
    }

    #[test]
    fn damaged_notes_do_not_end_the_program() {
        let notes = full(true);
        for file in [jpeg(&notes), png(&notes), webp(&notes), notes] {
            for length in 0..file.len() {
                read(&file[..length]);
            }
            for at in 0..file.len() {
                for value in [0, 1, 0x7F, 0xFF] {
                    let mut damaged = file.clone();
                    damaged[at] = value;
                    read(&damaged);
                }
            }
        }
    }

    #[test]
    fn values_are_written_for_people() {
        let named = |maker: &str, model: &str| named(Some(maker.into()), Some(model.into()));
        assert_eq!(
            named("NIKON CORPORATION", "NIKON Z 6"),
            Some("NIKON Z 6".into())
        );
        assert_eq!(named("Apple", "iPhone 15"), Some("Apple iPhone 15".into()));
        assert_eq!(seconds(0.5), "0.5 s");
        assert_eq!(seconds(30.0), "30 s");
        assert_eq!(seconds(0.0167), "1/60 s");
        assert_eq!(date("2024:13:09 14:05:06"), None);
        assert_eq!(date("    :  :     :  :  "), None);
        assert_eq!(bytes(1), "1 bytes");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(5 << 20), "5.0 MB");
        assert_eq!(bytes(3 << 40), "3072.0 GB");
    }

    #[test]
    fn a_file_has_its_size_and_length() {
        let path = std::env::temp_dir().join(format!("medium-details-{}", std::process::id()));
        let file = jpeg(&full(true));
        std::fs::write(&path, &file).unwrap();
        let found = rows(&path, (6, 4));
        std::fs::remove_file(&path).unwrap();
        let mut all = expected();
        all.push(("Size", "6 × 4 pixels".into()));
        all.push(("File size", format!("{} bytes", file.len())));
        assert_eq!(found, all);
        // A file that is gone still has the size of what is shown.
        assert_eq!(rows(&path, (6, 4)), [("Size", "6 × 4 pixels".into())]);
    }
}
