// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Draws every page of the interface into picture files, to look at them without a window:
//!
//! ```text
//! cargo run -p medium-ui --example draw-pages -- FOLDER [WIDTH HEIGHT SCALE]
//! ```

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::PathBuf;

use common::Drawing;
use image::RgbaImage;
use medium_core::Look;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let folder = PathBuf::from(arguments.first().expect("name a folder"));
    let number = |i: usize, usual: f64| arguments.get(i).map_or(usual, |n| n.parse().unwrap());
    let size = (number(1, 1280.0) as u32, number(2, 720.0) as u32);
    let mut drawing = Drawing::open(size, number(3, 1.0));
    std::fs::create_dir_all(&folder).expect("make the folder");
    for (i, view) in common::views().iter().enumerate() {
        for (name, dark) in [("dark", true), ("light", false)] {
            let look = Look {
                dark,
                motion: false,
                ..Look::default()
            };
            drawing.interface.show(view, &look);
            drawing.draw();
            let mut picture = RgbaImage::from_raw(size.0, size.1, drawing.pixels()).unwrap();
            // Something bright and dark in place of a video.
            for (x, y, pixel) in picture.enumerate_pixels_mut() {
                let behind = [150, 90 + y * 100 / size.1, 40 + x * 200 / size.0];
                let through = 255 - pixel.0[3] as u32;
                for (value, behind) in pixel.0.iter_mut().zip(behind) {
                    *value = (*value as u32 + behind * through / 255).min(255) as u8;
                }
                pixel.0[3] = 255;
            }
            let file = folder.join(format!("{i}-{:?}-{name}.png", view.page));
            picture.save(&file).expect("save the picture");
            println!("{}", file.display());
        }
    }
}
