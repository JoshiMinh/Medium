// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

// Not every user needs everything.
#![allow(dead_code)]

use std::sync::{Arc, LazyLock};

use medium_core::folder::Folder;
use medium_core::history::Card;
use medium_core::playlist::{Entry, Playlist};
use medium_core::queue::Queue;
use medium_core::settings::{Id, Settings, Value};
use medium_render::{Gpu, GpuChoice, Layer};
use medium_subtitles::{Content, Image, Lyrics, Place, Side, Span, Style, Text};
use medium_ui::{Interface, Page, Recent, Tile, View, Zoom};

pub const SIZE: (u32, u32) = (1280, 720);

/// Nothing was opened before.
pub const NOTHING: Recent = Recent {
    covers: [None, None, None, None],
    more: None,
    cards: [None, None, None],
    private: false,
    on: true,
    any: false,
    confirms_clear: false,
};

/// Something of every kind was opened before.
pub static RECENT: LazyLock<Recent> = LazyLock::new(|| {
    let card = |title: &str, detail: &str, progress| Card {
        title: title.into(),
        detail: detail.into(),
        progress,
        is_missing: false,
        is_stack: false,
    };
    Recent {
        cards: [
            Some(card("The Last Ferry", "47 min left", Some(0.64))),
            Some(card("Low Tide", "7 songs", None)),
            Some(Card {
                is_missing: true,
                is_stack: true,
                ..card("Lake trip", "48 pictures", None)
            }),
        ],
        any: true,
        ..NOTHING
    }
});

/// A video that is playing.
static NO_KEYS: medium_ui::Keyboard = medium_ui::Keyboard {
    keymap: medium_core::commands::Keymap::USUAL,
    waiting: None,
    clash: None,
};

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
    chapters: &[],
    bookmarks: &[],
    preview: None,
    editor: None,
    speed: 1.0,
    volume: 0.72,
    muted: false,
    full_screen: false,
    title_bar: false,
    maximised: false,
    active: true,
    queue: None,
    dropping: false,
    renaming: None,
    sound_track: "",
    has_subtitles: false,
    subtitles_name: "",
    subtitles: &[],
    lyrics: None,
    lyrics_time: 0.0,
    subtitle_size: 1.0,
    shape: 16.0 / 9.0,
    zoom: None,
    strip: &[],
    details: &[],
    faded: false,
    settings: None,
    note: "",
    palette: None,
    keyboard: &NO_KEYS,
    art: None,
    menu: None,
    mini: false,
    search_field: false,
    update: &medium_core::updates::Status::Unknown,
    recent: &NOTHING,
};

/// A folder without music, and which of its files is open, counted from 1.
pub fn folder(number: usize, count: usize) -> Queue {
    let mut queue = Queue::default();
    queue.show_folder(Folder {
        files: (1..=count).map(|i| format!("{i}.jpg").into()).collect(),
        at: number - 1,
        is_music: false,
    });
    queue
}

/// Songs, some with a length.
pub fn album(count: usize) -> Queue {
    let names = [
        "Moorings",
        "Slack Water",
        "Paper Boats",
        "Neap",
        "The Long Pier",
    ];
    let entry = |i: usize| Entry {
        title: names.get(i).map(|name| name.to_string()),
        length: (count < 10).then_some(200.0 + 17.0 * i as f64),
        ..Entry::file(format!("A much longer name of a song, number {i}.flac").into())
    };
    let mut queue = Queue::default();
    queue.show_playlist(Playlist {
        name: "Low Tide".into(),
        entries: (0..count).map(entry).collect(),
        left_out: 0,
    });
    queue.go_to(2);
    queue
}

/// Lyrics with times, one line every five seconds.
pub static SUNG: LazyLock<Arc<Lyrics>> = LazyLock::new(|| {
    let lines = (0..20).map(|i| {
        let time = i * 5;
        format!(
            "[{:02}:{:02}]Line {i}: we leave when the tide does\n",
            time / 60,
            time % 60
        )
    });
    Arc::new(Lyrics::parse(&lines.collect::<String>()).expect("there are words"))
});

/// Lyrics without times.
pub static WRITTEN: LazyLock<Arc<Lyrics>> = LazyLock::new(|| {
    let words = "We leave when the tide does,\nand not before.\n\n".repeat(20);
    Arc::new(Lyrics::parse(&words).expect("there are words"))
});

/// Some as usual and some not.
pub static SETTINGS: LazyLock<Settings> = LazyLock::new(|| {
    let mut settings = Settings::default();
    settings.set(Id::FullScreen, Value::Switch(true));
    settings.set(Id::SkipTime, Value::Number(10.0));
    settings
});

static PICTURES: LazyLock<Queue> = LazyLock::new(|| folder(7, 48));
static VIDEOS: LazyLock<Queue> = LazyLock::new(|| folder(2, 3));
static ALBUM: LazyLock<Queue> = LazyLock::new(|| album(7));
static MANY_SONGS: LazyLock<Queue> = LazyLock::new(|| {
    let mut queue = album(1200);
    queue.toggle_shuffle();
    queue.change_repeat();
    queue.go_to(600);
    queue
});

/// The strip below one of many files, with plain colours for thumbnails. The third file is a video,
/// and the fourth has no thumbnail.
pub fn strip(open: usize, count: usize, reach: usize) -> Vec<Tile> {
    let tile = |slot: usize| {
        let Some(number) = (open + slot)
            .checked_sub(reach)
            .filter(|number| (1..=count).contains(number))
        else {
            return Tile::default();
        };
        let shade = (number * 37 % 200) as u8;
        let pixel = move |i: u32| [shade, 120, 255 - shade - (i / 216 / 2) as u8 / 2, 255];
        let picture = medium_images::Image {
            width: 216,
            height: 144,
            pixels: (0..216 * 144).flat_map(pixel).collect(),
        };
        Tile {
            number,
            name: format!("{number}.jpg"),
            picture: (number != 3 && number != 4).then(|| Arc::new(picture)),
            is_current: number == open,
            is_video: number == 3,
        }
    };
    (0..=2 * reach).map(tile).collect()
}

static STRIP: LazyLock<Vec<Tile>> = LazyLock::new(|| strip(7, 48, 4));
static FIRST: LazyLock<Vec<Tile>> = LazyLock::new(|| strip(2, 48, 4));

pub static PICTURE: LazyLock<View> = LazyLock::new(|| View {
    page: Page::Picture,
    strip: &STRIP,
    can_play: false,
    has_sound: false,
    duration: None,
    chapters: &[],
    bookmarks: &[],
    preview: None,
    editor: None,
    speed: 1.0,
    queue: Some(&PICTURES),
    zoom: Some(Zoom {
        size: (6000, 4000),
        scale: 0.2,
        fits: true,
        part: 0.0,
    }),
    ..VIDEO
});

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

static PRIVATE: LazyLock<Recent> = LazyLock::new(|| Recent {
    private: true,
    any: true,
    confirms_clear: true,
    ..NOTHING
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
    let views = vec![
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
            queue: Some(&ALBUM),
            ..VIDEO
        },
        View {
            page: Page::Sound,
            name: "A much longer name of a song, number 599.flac",
            sound_track: "German",
            queue: Some(&MANY_SONGS),
            ..VIDEO
        },
        // Music with lyrics that follow it, and with plain ones.
        View {
            page: Page::Sound,
            name: "Slack Water",
            queue: Some(&ALBUM),
            lyrics: Some(&SUNG),
            lyrics_time: 12.0,
            ..VIDEO
        },
        View {
            page: Page::Sound,
            name: "Slack Water",
            lyrics: Some(&WRITTEN),
            ..VIDEO
        },
        PICTURE.clone(),
        // The first files of a folder, one of them a video.
        View {
            strip: &FIRST,
            ..PICTURE.clone()
        },
        View {
            zoom: Some(Zoom {
                size: (6000, 4000),
                scale: 1.25,
                fits: false,
                part: 0.4,
            }),
            ..PICTURE.clone()
        },
        View {
            queue: Some(&VIDEOS),
            ..VIDEO
        },
        View {
            dropping: true,
            ..start.clone()
        },
        start,
        problem,
        View {
            page: Page::Settings,
            settings: Some(&SETTINGS),
            ..VIDEO
        },
        View {
            has_subtitles: true,
            subtitles_name: "English",
            sound_track: "German",
            subtitles: &WORDS,
            queue: Some(&VIDEOS),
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
        View {
            maximised: true,
            active: false,
            ..VIDEO
        },
        View {
            page: Page::Start,
            recent: &RECENT,
            ..VIDEO
        },
        View {
            page: Page::Start,
            recent: &PRIVATE,
            ..VIDEO
        },
    ];
    let with_title_bar = |view| View {
        title_bar: true,
        ..view
    };
    views.into_iter().map(with_title_bar).collect()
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
