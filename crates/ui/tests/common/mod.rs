// Copyright © 2026 StackBase Inc. All rights reserved.

// Not every user needs everything.
#![allow(dead_code)]

use std::sync::{Arc, LazyLock};

use medium_render::{Gpu, GpuChoice, Layer};
use medium_subtitles::{Content, Image, Place, Side, Span, Style, Text};
use medium_ui::{Interface, Page, View, Zoom};

pub const SIZE: (u32, u32) = (1280, 720);

/// A video that is playing.
pub const VIDEO: View = View {
    page: Page::Video,
    awake: true,
    name: "The Last Ferry",
    problem_title: "",
    problem_detail: "",
    can_play: true,
    has_sound: true,
    playing: true,
    position: 5047.0,
    duration: Some(7900.0),
    volume: 0.72,
    muted: false,
    full_screen: false,
    place: None,
    dropping: false,
    sound_track: "",
    has_subtitles: false,
    subtitles_name: "",
    subtitles: &[],
    subtitle_size: 1.0,
    shape: 16.0 / 9.0,
    zoom: None,
    note: "",
};

pub const PICTURE: View = View {
    page: Page::Picture,
    can_play: false,
    has_sound: false,
    duration: None,
    place: Some((7, 48)),
    zoom: Some(Zoom {
        size: (6000, 4000),
        scale: 0.2,
        fits: true,
        part: 0.0,
    }),
    ..VIDEO
};

fn words(parts: &[(&str, Style)], down: Side) -> Arc<Content> {
    let span = |(text, style): &(&str, Style)| Span {
        text: text.to_string(),
        style: *style,
    };
    let place = Place {
        down,
        ..Place::default()
    };
    Arc::new(Content::Text(Text {
        spans: parts.iter().map(span).collect(),
        place,
    }))
}

/// Two lines at the bottom and one at the top.
pub static WORDS: LazyLock<Vec<Arc<Content>>> = LazyLock::new(|| {
    let plain = Style::default();
    let italic = Style {
        italic: true,
        ..plain
    };
    let yellow = Style {
        color: Some([255, 220, 60]),
        ..plain
    };
    vec![
        words(
            &[
                ("We leave when the ", plain),
                ("tide", italic),
                (" does,\n", plain),
                ("not before.", yellow),
            ],
            Side::End,
        ),
        words(&[("[wind]", plain)], Side::Start),
    ]
});

/// A red box near the bottom of a DVD's picture.
pub static BOX: LazyLock<Vec<Arc<Content>>> = LazyLock::new(|| {
    vec![Arc::new(Content::Image(Image {
        x: 180,
        y: 480,
        width: 360,
        height: 48,
        canvas: (720, 576),
        pixels: vec![1; 360 * 48],
        palette: vec![[0; 4], [255, 0, 0, 255]],
    }))]
});

/// Every page, and everything that can appear on one.
pub fn views() -> Vec<View<'static>> {
    let problem = View {
        page: Page::Problem,
        problem_title: "Medium can't open this file",
        problem_detail: "The format is not recognised.",
        ..VIDEO
    };
    let start = View {
        page: Page::Start,
        ..VIDEO
    };
    vec![
        VIDEO,
        View {
            playing: false,
            muted: true,
            full_screen: true,
            ..VIDEO
        },
        View {
            page: Page::Sound,
            name: "Slack Water",
            place: Some((1, 7)),
            ..VIDEO
        },
        PICTURE,
        View {
            zoom: Some(Zoom {
                size: (6000, 4000),
                scale: 1.25,
                fits: false,
                part: 0.4,
            }),
            ..PICTURE
        },
        View {
            place: Some((2, 3)),
            ..VIDEO
        },
        View {
            dropping: true,
            ..start.clone()
        },
        start,
        problem,
        View {
            has_subtitles: true,
            subtitles_name: "English",
            sound_track: "German",
            subtitles: &WORDS,
            place: Some((2, 3)),
            note: "Subtitles: English",
            ..VIDEO
        },
        View {
            awake: false,
            has_subtitles: true,
            subtitles_name: "English",
            subtitles: &WORDS,
            subtitle_size: 1.5,
            ..VIDEO
        },
        View {
            has_subtitles: true,
            subtitles: &BOX,
            ..VIDEO
        },
    ]
}

/// The interface on its own, and what it drew last.
pub struct Drawing {
    pub interface: Interface,
    gpu: Gpu,
    layer: Option<Layer>,
}

impl Drawing {
    pub fn open(size: (u32, u32), scale: f64) -> Self {
        let gpu = Gpu::open(&GpuChoice::Display).expect("open the GPU");
        let interface = Interface::new(&gpu, size, scale, "Ctrl").expect("open the interface");
        Self {
            interface,
            gpu,
            layer: None,
        }
    }

    /// Returns whether anything had changed.
    pub fn draw(&mut self) -> bool {
        let layer = self.interface.draw().expect("draw the interface");
        let changed = layer.is_some();
        self.layer = layer.or(self.layer.take());
        changed
    }

    /// Red, green, blue and opacity in rows from the top.
    pub fn pixels(&self) -> Vec<u8> {
        let layer = self.layer.as_ref().expect("draw first");
        let size = layer.size();
        let row = (size.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: row as u64 * size.height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let target = wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        };
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(layer.as_image_copy(), target, size);
        self.gpu.queue.submit([encoder.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |result| result.unwrap());
        self.gpu.finish();
        let data = buffer.slice(..).get_mapped_range().unwrap();
        let rows = data.chunks(row as usize);
        rows.flat_map(|r| r[..size.width as usize * 4].to_vec())
            .collect()
    }
}
