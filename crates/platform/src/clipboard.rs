// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! What goes on the clipboard, and the bytes that the systems want for it.

use std::path::{Path, PathBuf};

/// Something to paste somewhere else.
#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    /// A picture twice: as a PNG, which keeps what can be seen through, and as a bitmap on white
    /// for programs that know nothing else.
    Picture { png: Vec<u8>, dib: Vec<u8> },
    /// A file, which pasting copies.
    File(PathBuf),
}

impl Clip {
    /// `rgba` holds the rows of the picture from the top, and `png` the same picture as a file.
    pub fn picture(width: u32, height: u32, rgba: &[u8], png: Vec<u8>) -> Self {
        let dib = dib(width, height, rgba);
        Self::Picture { png, dib }
    }
}

/// The size of the header of a bitmap.
const HEADER: u32 = 40;

/// A bitmap as Windows keeps it in memory: a header, then 32 bits a pixel as blue, green, red and
/// nothing, with the bottom row first.
fn dib(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row = width as usize * 4;
    let size = row * height as usize;
    let mut data = Vec::with_capacity(HEADER as usize + size);
    data.extend(HEADER.to_le_bytes());
    data.extend(width.to_le_bytes());
    data.extend(height.to_le_bytes());
    // One plane, 32 bits.
    data.extend(1u16.to_le_bytes());
    data.extend(32u16.to_le_bytes());
    // Not compressed.
    data.extend(0u32.to_le_bytes());
    data.extend((size as u32).to_le_bytes());
    // No resolution and no table of colours.
    data.extend([0; 16]);
    for line in rgba.chunks_exact(row.max(1)).rev() {
        for pixel in line.as_chunks::<4>().0 {
            let alpha = u32::from(pixel[3]);
            let on_white = |colour: u8| {
                let mixed = u32::from(colour) * alpha + 255 * (255 - alpha);
                ((mixed + 127) / 255) as u8
            };
            data.extend([
                on_white(pixel[2]),
                on_white(pixel[1]),
                on_white(pixel[0]),
                0,
            ]);
        }
    }
    data
}

/// The list of one file that Windows pastes, from its path in UTF-16.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn drop_files(path: &[u16]) -> Vec<u8> {
    // Where the names start, a point that means nothing here, and that the names are wide.
    let mut data = Vec::new();
    data.extend(20u32.to_le_bytes());
    data.extend([0; 12]);
    data.extend(1u32.to_le_bytes());
    // The name ends with a zero, and so does the list.
    for unit in path.iter().copied().chain([0, 0]) {
        data.extend(unit.to_le_bytes());
    }
    data
}

/// The list of one file that other desktops paste.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(crate) fn uri_list(path: &Path) -> String {
    let mut list = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                list.push(char::from(byte));
            }
            _ => list.push_str(&format!("%{byte:02X}")),
        }
    }
    list.push_str("\r\n");
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bitmap_starts_at_the_bottom_and_lies_on_white() {
        // Red above, and nothing to see below.
        let data = dib(1, 2, &[255, 0, 0, 255, 0, 0, 0, 0]);
        assert_eq!(data.len(), 48);
        assert_eq!(data[..4], 40u32.to_le_bytes());
        assert_eq!(data[4..8], 1u32.to_le_bytes());
        assert_eq!(data[8..12], 2u32.to_le_bytes());
        assert_eq!(data[14..16], 32u16.to_le_bytes());
        assert_eq!(data[40..], [255, 255, 255, 0, 0, 0, 255, 0]);
    }

    #[test]
    fn a_list_of_files_ends_twice() {
        let data = drop_files(&[u16::from(b'a')]);
        assert_eq!(data[..4], 20u32.to_le_bytes());
        assert_eq!(data[16..20], 1u32.to_le_bytes());
        assert_eq!(data[20..], [b'a', 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_uri_has_no_spaces() {
        let list = uri_list(Path::new("/a b/é.mp4"));
        assert_eq!(list, "file:///a%20b/%C3%A9.mp4\r\n");
    }
}
