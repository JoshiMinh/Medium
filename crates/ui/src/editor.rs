// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! The panels that trim, edit and convert: what they show and what they report.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};

use crate::generated::{self, Drag, Editing, EditorKind, Main, QueueEntry};
use crate::{Action, Preview, Step};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Panel {
    #[default]
    Picture,
    Trim,
    Convert,
    /// Converts many files.
    Batch,
}

/// One job of the queue of conversions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueueRow {
    pub id: u64,
    pub name: String,
    pub state: String,
    pub can_cancel: bool,
}

/// The queue as the Convert panel shows it. Without rows, there is none to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueueView {
    pub rows: Vec<QueueRow>,
    pub summary: String,
    /// Of all jobs, from 0 to 1.
    pub progress: f64,
    pub paused: bool,
    /// Some job waits or runs.
    pub running: bool,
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
    pub queue: QueueView,
    /// The files of a batch, by name.
    pub files: Vec<String>,
    /// The formats and sizes that a batch can take. Without any, there is nothing to choose.
    pub formats: Vec<String>,
    pub sizes: Vec<String>,
    /// Empty if the format has no quality.
    pub quality_text: String,
    pub folder: String,
    pub presets: Vec<String>,
    pub preset: Option<usize>,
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
    /// Holds the queue, or goes on with it.
    Pause,
    /// Cancels the job of this number.
    Cancel(u64),
    CancelAll,
    /// Goes to the page that converts many files.
    Many,
    AddFiles,
    AddFolder,
    RemoveFile(usize),
    ClearFiles,
    /// The size of this place in the list.
    Size(usize),
    UsualQuality,
    ChooseFolder,
    /// New files go beside the originals.
    Beside,
    Preset(usize),
    SavePreset,
    RenamePreset,
    RemovePreset,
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
                "pause" => Edit::Pause,
                "cancel" => Edit::Cancel(place as u64),
                "cancel-all" => Edit::CancelAll,
                "many" => Edit::Many,
                "add-files" => Edit::AddFiles,
                "add-folder" => Edit::AddFolder,
                "remove-file" => Edit::RemoveFile(place),
                "clear" => Edit::ClearFiles,
                "size" => Edit::Size(place),
                "usual" => Edit::UsualQuality,
                "folder" => Edit::ChooseFolder,
                "beside" => Edit::Beside,
                "preset" => Edit::Preset(place),
                "preset-save" => Edit::SavePreset,
                "preset-rename" => Edit::RenamePreset,
                "preset-remove" => Edit::RemovePreset,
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

fn words(texts: &[String]) -> ModelRc<SharedString> {
    let texts: Vec<SharedString> = texts.iter().map(|text| text.as_str().into()).collect();
    ModelRc::new(VecModel::from(texts))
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
        let jobs: Vec<QueueEntry> = editor
            .queue
            .rows
            .iter()
            .map(|row| QueueEntry {
                id: i32::try_from(row.id).unwrap_or(i32::MAX),
                name: row.name.as_str().into(),
                state: row.state.as_str().into(),
                can_cancel: row.can_cancel,
            })
            .collect();
        main.set_editor(generated::Editor {
            kind: match editor.panel {
                Panel::Picture => EditorKind::Picture,
                Panel::Trim => EditorKind::Trim,
                Panel::Convert => EditorKind::Convert,
                Panel::Batch => EditorKind::Batch,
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
            queue: ModelRc::new(VecModel::from(jobs)),
            summary: editor.queue.summary.as_str().into(),
            progress: editor.queue.progress as f32,
            paused: editor.queue.paused,
            running: editor.queue.running,
            files: words(&editor.files),
            formats: words(&editor.formats),
            sizes: words(&editor.sizes),
            quality_text: editor.quality_text.as_str().into(),
            folder: editor.folder.as_str().into(),
            presets: words(&editor.presets),
            preset: editor.preset.map_or(-1, |place| place as i32),
            busy: editor.busy,
        });
    }
}
