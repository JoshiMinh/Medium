// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The notes that cameras put at the start of their JPEG files. `ffmpeg` can't write them.

/// The part of a JPEG file with how the camera was held and a small preview, which may be empty.
pub fn notes(orientation: u16, preview: &[u8], little: bool) -> Vec<u8> {
    let short = |value: u16| match little {
        true => value.to_le_bytes(),
        false => value.to_be_bytes(),
    };
    let long = |value: u32| match little {
        true => value.to_le_bytes(),
        false => value.to_be_bytes(),
    };
    let entry =
        |tag, kind, value: [u8; 4]| [&short(tag)[..], &short(kind), &long(1), &value].concat();
    let one = |value| {
        let [a, b] = short(value);
        [a, b, 0, 0]
    };
    let mut notes = if little { *b"II*\0" } else { *b"MM\0*" }.to_vec();
    notes.extend(long(8));
    // The first list at 8, the second right after it at 26, the preview after that.
    notes.extend(short(1));
    notes.extend(entry(0x0112, 3, one(orientation)));
    notes.extend(long(26));
    notes.extend(short(2));
    notes.extend(entry(0x0201, 4, long(56)));
    notes.extend(entry(0x0202, 4, long(preview.len() as u32)));
    notes.extend(long(0));
    notes.extend(preview);
    let mut part = vec![0xFF, 0xE1];
    part.extend((notes.len() as u16 + 8).to_be_bytes());
    part.extend(b"Exif\0\0");
    part.extend(notes);
    part
}

/// The start of a camera picture: its notes, then the part that says how large it is. No pixels.
pub fn photo(
    (width, height): (u16, u16),
    orientation: u16,
    preview: &[u8],
    little: bool,
) -> Vec<u8> {
    let mut file = vec![0xFF, 0xD8];
    file.extend(notes(orientation, preview, little));
    file.extend([0xFF, 0xC0, 0, 17, 8]);
    file.extend(height.to_be_bytes());
    file.extend(width.to_be_bytes());
    file
}
