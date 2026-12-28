// Copyright © 2026 StackBase Inc. All rights reserved.

//! The panels that trim, edit and convert: what they show and what they report.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::generated::{self, Drag, Editing, EditorKind, Main};
use crate::{Action, Preview, Step};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Panel {
    #[default]
    Picture,
    Trim,
    Convert,
}

/// What a panel shows. The meaning of the fields is in `editor.slint`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Editor {
    pub panel: Panel,
    pub title: String,
    pub picture: Option<Arc<Preview>>,
    pub frames: Vec<Arc<Preview>>,
    /// Left, top, width and height of the kept part of a picture, as parts of it.
    pub crop: [f64; 4],
    /// Start and end of the kept part of a file, as parts of it.
    pub span: [f64; 2],
    pub now: f64,
    pub info: String,
    pub note: String,
    pub choice: usize,
    pub format: usize,
    pub quality: u8,
    /// Brightness, contrast and saturation, from -100 to 100.
    pub adjust: [i32; 3],
    pub first: String,
    pub second: String,
    pub sound_only: bool,
    pub progress: Option<f64>,
    pub busy: bool,
}

/// What the user did in a panel.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Close,
    /// A ratio, what to keep or what to convert to.
    Choose(usize),
    /// Left, right, mirrored or upside down.
    Turn(usize),
    Format(usize),
    /// Better by this much, or worse if below zero.
    Quality(i32),
    /// Brightness, contrast or saturation, and its new value.
    Adjust(usize, i32),
    /// Saves or converts.
    Go,
    /// Puts the result on the clipboard instead.
    Copy,
    Stop,
    Play,
    /// The pointer on the picture or the strip, at these parts of its width and height.
    Point(Step, f64, f64),
    First(String),
    Second(String),
}

pub(crate) fn connect(main: &Main, actions: &Rc<RefCell<Vec<Action>>>) {
    let panels = main.global::<Editing>();
    let add = |actions: &Rc<RefCell<Vec<Action>>>| {
        let actions = actions.clone();
        move |edit: Edit| actions.borrow_mut().push(Action::Edit(edit))
    };
    panels.on_press({
        let add = add(actions);
        move |what, index| {
            let place = index.max(0) as usize;
            add(match what.as_str() {
                "close" => Edit::Close,
                "choice" => Edit::Choose(place),
                "turn" => Edit::Turn(place),
                "format" => Edit::Format(place),
                "quality" => Edit::Quality(index),
                "brightness" => Edit::Adjust(0, index),
                "contrast" => Edit::Adjust(1, index),
                "saturation" => Edit::Adjust(2, index),
                "go" => Edit::Go,
                "copy" => Edit::Copy,
                "stop" => Edit::Stop,
                "play" => Edit::Play,
                _ => return,
            });
        }
    });
    panels.on_point({
        let add = add(actions);
        move |_, step, x, y| {
            let step = match step {
                Drag::Start => Step::Start,
                Drag::Move => Step::Move,
                Drag::End => Step::End,
            };
            add(Edit::Point(step, x.into(), y.into()));
        }
    });
    panels.on_write({
        let add = add(actions);
        move |what, text| {
            add(match what.as_str() {
                "first" => Edit::First(text.into()),
                _ => Edit::Second(text.into()),
            });
        }
    });
}

fn image(preview: &Preview) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &preview.pixels,
        preview.width,
        preview.height,
    ))
}

/// What Slint has, so that pictures are not handed over again every time.
#[derive(Default)]
pub(crate) struct Shown(RefCell<Option<Editor>>);

impl Shown {
    pub fn show(&self, main: &Main, editor: Option<&Editor>) {
        let mut shown = self.0.borrow_mut();
        if shown.as_ref() == editor {
            return;
        }
        *shown = editor.cloned();
        let Some(editor) = editor else {
            main.set_editor(generated::Editor::default());
            return;
        };
        let frames: Vec<Image> = editor.frames.iter().map(|frame| image(frame)).collect();
        let picture = editor.picture.as_deref();
        let [left, top, width, height] = editor.crop.map(|part| part as f32);
        main.set_editor(generated::Editor {
            kind: match editor.panel {
                Panel::Picture => EditorKind::Picture,
                Panel::Trim => EditorKind::Trim,
                Panel::Convert => EditorKind::Convert,
            },
            title: editor.title.as_str().into(),
            picture: picture.map(image).unwrap_or_default(),
            shape: picture.map_or(1.0, |p| p.width as f32 / p.height.max(1) as f32),
            frames: ModelRc::new(VecModel::from(frames)),
            left,
            top,
            width,
            height,
            from: editor.span[0] as f32,
            to: editor.span[1] as f32,
            now: editor.now as f32,
            info: editor.info.as_str().into(),
            note: editor.note.as_str().into(),
            choice: editor.choice as i32,
            format: editor.format as i32,
            quality: editor.quality.into(),
            brightness: editor.adjust[0],
            contrast: editor.adjust[1],
            saturation: editor.adjust[2],
            first: editor.first.as_str().into(),
            second: editor.second.as_str().into(),
            sound_only: editor.sound_only,
            progress: editor.progress.map_or(-1.0, |part| part as f32),
            busy: editor.busy,
        });
    }
}
