// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The pictures on the cards of the start page: a picture itself, a moment of a video, or the cover
//! of a song. Each is made on a thread of its own, kept in memory and nowhere else.

use std::collections::HashMap;
use std::collections::hash_map;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use medium_core::formats::Kind;
use medium_core::history::Record;
use medium_images::{Image, thumbnail};
use medium_media::Shots;
use medium_ui::{Cover, Page};

use crate::{App, Event, art, preloads, viewer};

/// The size of a card of the start page, without the scale of the display.
const CARD: (f64, f64) = (260.0, 150.0);

/// Where a video that would start from its beginning is looked at, as a part of its length. Its
/// first picture is often black.
const INTO: f64 = 0.1;

/// What a card shows a picture of: a file, and for a video where in it, in whole seconds.
pub type Moment = (PathBuf, u64);

#[derive(Default)]
pub struct Covers {
    /// Nothing while a picture is being made, and where there is none.
    made: HashMap<Moment, Option<Cover>>,
}

impl Covers {
    pub fn take(&mut self, moment: Moment, picture: Arc<Image>) {
        // A card may stand for something else by now.
        if let Some(place) = self.made.get_mut(&moment) {
            *place = Some(Cover(picture));
        }
    }
}

fn moment(record: &Record) -> Moment {
    let at = match record.kind {
        Kind::Video => record.start + record.resume_at().unwrap_or(record.duration * INTO),
        _ => 0.0,
    };
    (record.path.clone(), at as u64)
}

impl App {
    /// The pictures that are ready for these cards.
    pub fn covers_of(&self, records: [Option<&Record>; 4]) -> [Option<Cover>; 4] {
        records.map(|record| -> Option<Cover> { self.covers.made.get(&moment(record?))?.clone() })
    }

    /// Starts to make the pictures of the cards that have none, while the start page is visible.
    pub fn find_covers(&mut self) {
        if self.shown.page != Some(Page::Start) || self.are_settings_open() {
            return;
        }
        // Made for exactly the pixels of a card, so that nothing shrinks it roughly later.
        let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
        let size = [CARD.0, CARD.1].map(|side| (side * scale).round() as u32);
        let records = self.recent_records().into_iter().flatten();
        let wanted: Vec<_> = records.map(|one| (moment(one), one.kind)).collect();
        // Only what the cards show takes memory.
        self.covers
            .made
            .retain(|made, _| wanted.iter().any(|(moment, _)| moment == made));
        for (moment, kind) in wanted {
            let hash_map::Entry::Vacant(place) = self.covers.made.entry(moment.clone()) else {
                continue;
            };
            place.insert(None);
            let events = self.events.clone();
            let thread = std::thread::Builder::new().name("covers".into());
            // Without it, the card keeps its icon.
            let _ = thread.spawn(move || {
                let (path, at) = &moment;
                // A damaged file must not take the program with it.
                let made = catch_unwind(AssertUnwindSafe(|| make(path, kind, *at as f64, size)));
                if let Ok(Some(picture)) = made {
                    let _ = events.send_event(Event::Cover(moment, Arc::new(picture)));
                }
            });
        }
    }
}

fn make(path: &Path, kind: Kind, at: f64, [wide, high]: [u32; 2]) -> Option<Image> {
    let whole = match kind {
        // From twice as wide, so that the last step of shrinking is a good one.
        Kind::Video => frame(path, at, 2 * wide),
        Kind::Audio => art::cover(path).map(|(width, height, pixels)| image(width, height, pixels)),
        _ => picture(path),
    }?;
    Some(thumbnail::fill_to(&whole, (wide, high)))
}

/// A picture file, unless it would need more memory than a preload may.
fn picture(path: &Path) -> Option<Image> {
    viewer::size(path).filter(|size| *size <= preloads::MOST_MEMORY)?;
    viewer::first_image(path).ok()
}

/// The keyframe of a video at or before a time, in seconds.
fn frame(path: &Path, at: f64, width: u32) -> Option<Image> {
    let mut shots = Shots::open(path, width).ok()?;
    // A file that can't seek gives its first picture.
    let _ = shots.seek(at);
    let shot = shots.next(f64::NEG_INFINITY).ok()??;
    let size = (shot.width, shot.height);
    let (width, height, pixels) = medium_edit::upright(size, shot.pixels, shot.orientation).ok()?;
    Some(image(width, height, pixels))
}

/// From pixels whose colours are not yet multiplied by their opacity.
fn image(width: u32, height: u32, mut pixels: Vec<u8>) -> Image {
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        for value in &mut pixel[..3] {
            *value = (u16::from(*value) * alpha / 255) as u8;
        }
    }
    Image {
        width,
        height,
        pixels,
    }
}
