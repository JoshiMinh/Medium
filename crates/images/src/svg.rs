// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Draws SVG files, compressed ones too.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use flate2::read::GzDecoder;
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::fontdb::Database;
use resvg::usvg::{ImageHrefResolver, Options, Tree};

use crate::Image;

/// These pictures have no size of their own in pixels. This one looks sharp on most displays and
/// is still drawn quickly.
pub const LONGEST_SIDE: u32 = 2560;

/// The longest text we read. Compressed files can claim to be tiny and grow without end.
const MOST_TEXT: u64 = 64 << 20;

pub fn draw(path: &Path) -> Result<Image, String> {
    draw_at(path, LONGEST_SIDE)
}

/// Draws a file with this many pixels on its longer side.
pub fn draw_at(path: &Path, longest_side: u32) -> Result<Image, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    draw_data(read(file)?, longest_side)
}

/// Draws the content of a file, with this many pixels on its longer side.
pub fn draw_data(mut text: Vec<u8>, longest_side: u32) -> Result<Image, String> {
    if text.starts_with(b"\x1F\x8B") {
        text = read(GzDecoder::new(&text[..]))?;
    }
    let text = String::from_utf8(text).map_err(|_| "the text is not in UTF-8")?;
    let tree = Tree::from_str(&text, &options(&text)).map_err(|e| e.to_string())?;

    let size = tree.size();
    let scale = longest_side as f32 / size.width().max(size.height());
    let pixels = |side: f32| ((side * scale).round() as u32).clamp(1, longest_side.max(1));
    let (width, height) = (pixels(size.width()), pixels(size.height()));
    let mut picture = Pixmap::new(width, height).ok_or("not enough memory")?;
    // Like a web page. Most of these files are black drawings on nothing, and would be invisible.
    picture.fill(Color::WHITE);
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut picture.as_mut(),
    );
    Ok(Image {
        width,
        height,
        pixels: picture.take(),
    })
}

fn read(source: impl Read) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let read = source.take(MOST_TEXT + 1).read_to_end(&mut data);
    read.map_err(|e| e.to_string())?;
    match data.len() as u64 > MOST_TEXT {
        true => Err("the file is too large".into()),
        false => Ok(data),
    }
}

fn options(text: &str) -> Options<'static> {
    let mut options = Options {
        image_href_resolver: ImageHrefResolver {
            resolve_data: ImageHrefResolver::default_data_resolver(),
            // Never opens another file. A path to a server would tell it who looks at the picture,
            // and Windows would even try to sign in there.
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    };
    // Finding all fonts takes a while, and few pictures need them.
    if text.contains("<text") || text.contains(":text") {
        static FONTS: OnceLock<Arc<Database>> = OnceLock::new();
        let load = || {
            let mut fonts = Database::new();
            fonts.load_system_fonts();
            Arc::new(fonts)
        };
        options.fontdb = FONTS.get_or_init(load).clone();
    }
    options
}
